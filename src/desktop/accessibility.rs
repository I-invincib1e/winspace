//! The layered HWND has no native child windows. Expose the same button list
//! to UI Automation, with screen bounds derived from the drawing transform.
#![allow(non_snake_case, non_upper_case_globals)]
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{E_OUTOFMEMORY, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, SAFEARRAY,
};
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::core::{Error, HRESULT, IUnknown, Interface, Result, implement};
use windows_sys::Win32::Foundation::{HWND as RawWindow, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, PostMessageW, WM_APP};

use super::geometry::Geometry;
use super::panel::{Action, Button, Panel};

pub const REQUEST: u32 = WM_APP + 5;
pub const ROOT: i32 = UiaRootObjectId;

pub struct Apartment;

impl Apartment {
    pub fn start() -> std::io::Result<Self> {
        // SAFETY: created once on the window thread and released after its loop.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            let _ = UiaDisconnectAllProviders();
            CoUninitialize();
        }
    }
}

#[derive(Clone, Copy)]
struct Item {
    id: i32,
    button: Button,
    bounds: UiaRect,
}

#[derive(Default)]
struct State {
    window: isize,
    generation: u64,
    last_id: i32,
    bounds: UiaRect,
    items: Vec<Item>,
    scratch: Vec<Item>,
    focus: Option<i32>,
    name: String,
}

#[derive(Default, Clone)]
pub struct Tree(Arc<Mutex<State>>);

fn unavailable() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

impl Tree {
    fn element(&self, id: Option<i32>) -> Element {
        Element {
            tree: self.clone(),
            id,
        }
    }

    pub fn respond(&self, hwnd: RawWindow, wp: usize, lp: isize) -> isize {
        let root = self.element(None).simple();
        unsafe { UiaReturnRawElementProvider(HWND(hwnd), WPARAM(wp), LPARAM(lp), &root).0 }
    }

    pub fn clear(&self) {
        let mut state = self.0.lock().unwrap();
        state.window = 0;
        state.items.clear();
        state.scratch.clear();
        state.focus = None;
        state.name.clear();
    }

    pub fn action(&self, id: i32) -> Option<Action> {
        let state = self.0.lock().ok()?;
        Some(
            state
                .items
                .iter()
                .find(|i| i.id == id && i.button.enabled)?
                .button
                .action,
        )
    }

    pub fn publish(
        &self,
        hwnd: RawWindow,
        geometry: Geometry,
        panel: &Panel,
        focus: Option<usize>,
        generation: u64,
    ) {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return;
        }
        let mut state = self.0.lock().unwrap();
        state.window = hwnd as isize;
        state.bounds = UiaRect {
            left: rect.left.into(),
            top: rect.top.into(),
            width: (rect.right - rect.left).into(),
            height: (rect.bottom - rect.top).into(),
        };
        let mut name = String::from("INV Island");
        for label in &panel.labels {
            if !label.text.is_empty() && label.font != super::panel::Font::NoteBody {
                name.push_str(", ");
                name.push_str(&label.text);
            }
        }
        if panel
            .buttons
            .iter()
            .any(|b| matches!(b.action, Action::Timer(inv_island::TimerAction::Done(_))))
        {
            name = "INV Island, Focus complete".into();
        }
        state.name = name;
        let previous = std::mem::take(&mut state.items);
        let mut focused = None;
        for (index, button) in panel.buttons.iter().enumerate() {
            let Some(bounds) = geometry.button_rect(panel, button) else {
                continue;
            };
            // Retire the old identity when an action or player changes, even
            // if its replacement occupies the exact same position.
            let id = previous
                .iter()
                .find(|item| {
                    item.button.action == button.action
                        && item.button.enabled == button.enabled
                        && (!matches!(button.action, Action::Media(_))
                            || state.generation == generation)
                })
                .map(|item| item.id)
                .unwrap_or_else(|| {
                    state.last_id = state.last_id.checked_add(1).unwrap_or(1);
                    state.last_id
                });
            if focus == Some(index) {
                focused = Some(id);
            }
            state.items.push(Item {
                id,
                button: *button,
                bounds: UiaRect {
                    left: (rect.left + bounds.left).into(),
                    top: (rect.top + bounds.top).into(),
                    width: (bounds.right - bounds.left).into(),
                    height: (bounds.bottom - bounds.top).into(),
                },
            });
        }
        state.generation = generation;
        let changed = previous
            .iter()
            .map(|i| i.id)
            .ne(state.items.iter().map(|i| i.id));
        let moved = state.focus != focused;
        state.focus = focused;
        drop(state);
        // Providers can be called synchronously while raising events. Never
        // hold the tree lock or the window's RefCell borrow across UIA calls.
        unsafe {
            if (changed || moved) && UiaClientsAreListening().as_bool() {
                if changed {
                    let _ = UiaRaiseStructureChangedEvent(
                        &self.element(None).simple(),
                        StructureChangeType_ChildrenInvalidated,
                        null_mut(),
                        0,
                    );
                }
                if moved && focused.is_some() {
                    let _ = UiaRaiseAutomationEvent(
                        &self.element(focused).simple(),
                        UIA_AutomationFocusChangedEventId,
                    );
                }
            }
        }
    }

    pub fn publish_liquid(
        &self,
        hwnd: RawWindow,
        buttons: &[(Button, RECT)],
        focus: Option<usize>,
        name: String,
        generation: u64,
    ) {
        let mut rect = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return;
        }
        let mut guard = self.0.lock().unwrap();
        let state = &mut *guard;
        state.window = hwnd as isize;
        state.bounds = UiaRect {
            left: rect.left.into(),
            top: rect.top.into(),
            width: (rect.right - rect.left).into(),
            height: (rect.bottom - rect.top).into(),
        };
        state.name = name;
        std::mem::swap(&mut state.items, &mut state.scratch);
        state.items.clear();
        let mut focused = None;
        for (index, (button, bounds)) in buttons.iter().enumerate() {
            if bounds.left >= bounds.right || bounds.top >= bounds.bottom {
                continue;
            }
            let id = state
                .scratch
                .iter()
                .find(|item| {
                    item.button.action == button.action
                        && item.button.enabled == button.enabled
                        && (!matches!(button.action, Action::Media(_))
                            || state.generation == generation)
                        && !state.items.iter().any(|used| used.id == item.id)
                })
                .map(|item| item.id)
                .unwrap_or_else(|| {
                    state.last_id = state.last_id.checked_add(1).unwrap_or(1);
                    state.last_id
                });
            if focus == Some(index) {
                focused = Some(id);
            }
            state.items.push(Item {
                id,
                button: *button,
                bounds: UiaRect {
                    left: (rect.left + bounds.left).into(),
                    top: (rect.top + bounds.top).into(),
                    width: (bounds.right - bounds.left).into(),
                    height: (bounds.bottom - bounds.top).into(),
                },
            });
        }
        state.generation = generation;
        let changed = state
            .scratch
            .iter()
            .map(|i| i.id)
            .ne(state.items.iter().map(|i| i.id));
        let moved = state.focus != focused;
        state.focus = focused;
        drop(guard);
        // Providers can be called synchronously while raising events. Never
        // hold the tree lock or the window's RefCell borrow across UIA calls.
        unsafe {
            if (changed || moved) && UiaClientsAreListening().as_bool() {
                if changed {
                    let _ = UiaRaiseStructureChangedEvent(
                        &self.element(None).simple(),
                        StructureChangeType_ChildrenInvalidated,
                        null_mut(),
                        0,
                    );
                }
                if moved && focused.is_some() {
                    let _ = UiaRaiseAutomationEvent(
                        &self.element(focused).simple(),
                        UIA_AutomationFocusChangedEventId,
                    );
                }
            }
        }
    }
}

#[derive(Clone)]
struct Element {
    tree: Tree,
    id: Option<i32>,
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
struct RootProvider {
    element: Element,
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider
)]
struct ControlProvider {
    element: Element,
}

impl Element {
    fn simple(&self) -> IRawElementProviderSimple {
        if self.id.is_some() {
            ControlProvider {
                element: self.clone(),
            }
            .into()
        } else {
            RootProvider {
                element: self.clone(),
            }
            .into()
        }
    }

    fn query<T>(&self, read: impl FnOnce(&State, Option<Item>) -> T) -> Result<T> {
        let state = self.tree.0.lock().map_err(|_| unavailable())?;
        if state.window == 0 {
            return Err(unavailable());
        }
        let item = self
            .id
            .map(|id| {
                state
                    .items
                    .iter()
                    .find(|i| i.id == id)
                    .copied()
                    .ok_or_else(unavailable)
            })
            .transpose()?;
        Ok(read(&state, item))
    }

    fn request(&self, focus: bool) -> Result<()> {
        let (window, enabled) =
            self.query(|state, item| (state.window, item.is_none_or(|i| i.button.enabled)))?;
        if !enabled {
            return Err(Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTENABLED as i32)));
        }
        // IDs are checked again on the UI thread. No raw COM or Rust pointer
        // travels in an asynchronous window message.
        if unsafe {
            PostMessageW(
                window as RawWindow,
                REQUEST,
                self.id.unwrap_or(0) as usize,
                focus as isize,
            )
        } == 0
        {
            return Err(unavailable());
        }
        Ok(())
    }

    fn property(&self, key: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.query(|state, item| {
            let enabled = item.is_none_or(|v| v.button.enabled);
            match key {
                UIA_NamePropertyId => {
                    VARIANT::from(item.map_or(state.name.as_str(), |v| v.button.name()))
                }
                UIA_ControlTypePropertyId => VARIANT::from(if item.is_some() {
                    UIA_ButtonControlTypeId.0
                } else {
                    UIA_PaneControlTypeId.0
                }),
                UIA_IsEnabledPropertyId => enabled.into(),
                UIA_IsKeyboardFocusablePropertyId => (item.is_some() && enabled).into(),
                UIA_HasKeyboardFocusPropertyId => (item.is_some() && state.focus == self.id).into(),
                UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => true.into(),
                UIA_IsInvokePatternAvailablePropertyId => item.is_some().into(),
                UIA_IsOffscreenPropertyId => false.into(),
                _ => VARIANT::default(),
            }
        })
    }

    fn navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if self.id.is_some() && direction == NavigateDirection_Parent {
            return self.tree.element(None).simple().cast();
        }
        let next = self.query(|state, item| {
            let list = &state.items;
            match (item, direction) {
                (None, NavigateDirection_FirstChild) => list.first(),
                (None, NavigateDirection_LastChild) => list.last(),
                (Some(current), NavigateDirection_NextSibling) => {
                    list.iter().skip_while(|i| i.id != current.id).nth(1)
                }
                (Some(current), NavigateDirection_PreviousSibling) => {
                    list.iter().rev().skip_while(|i| i.id != current.id).nth(1)
                }
                _ => None,
            }
            .map(|i| i.id)
        })?;
        // windows-core uses Error::empty() for S_OK with no returned object.
        self.tree
            .element(Some(next.ok_or_else(Error::empty)?))
            .simple()
            .cast()
    }
}

fn runtime_id(id: Option<i32>) -> Result<*mut SAFEARRAY> {
    let Some(id) = id else { return Ok(null_mut()) };
    // SAFETY: construct a two-element VT_I4 array. Ownership passes to UIA
    // on success, otherwise we destroy the array before returning.
    unsafe {
        let array = SafeArrayCreateVector(VT_I4, 0, 2);
        if array.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        for (index, value) in [UiaAppendRuntimeId as i32, id].iter().enumerate() {
            if let Err(e) =
                SafeArrayPutElement(array, &(index as i32), std::ptr::from_ref(value).cast())
            {
                let _ = SafeArrayDestroy(array);
                return Err(e);
            }
        }
        Ok(array)
    }
}

macro_rules! common_provider {
    ($provider:ty) => {
        impl IRawElementProviderSimple_Impl for $provider {
            fn ProviderOptions(&self) -> Result<ProviderOptions> {
                Ok(ProviderOptions_ServerSideProvider | ProviderOptions_ProviderOwnsSetFocus)
            }
            fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
                if id == UIA_InvokePatternId && self.element.id.is_some() {
                    self.element.simple().cast::<IInvokeProvider>()?.cast()
                } else {
                    Err(Error::empty())
                }
            }
            fn GetPropertyValue(&self, key: UIA_PROPERTY_ID) -> Result<VARIANT> {
                self.element.property(key)
            }
            fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
                if self.element.id.is_some() {
                    return Err(Error::empty());
                }
                let hwnd = self.element.query(|s, _| s.window)?;
                unsafe { UiaHostProviderFromHwnd(HWND(hwnd as RawWindow)) }
            }
        }
        impl IRawElementProviderFragment_Impl for $provider {
            fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
                self.element.navigate(d)
            }
            fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
                runtime_id(self.element.id)
            }
            fn BoundingRectangle(&self) -> Result<UiaRect> {
                self.element.query(|s, i| i.map_or(s.bounds, |v| v.bounds))
            }
            fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
                Ok(null_mut())
            }
            fn SetFocus(&self) -> Result<()> {
                self.element.request(true)
            }
            fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
                self.element.tree.element(None).simple().cast()
            }
        }
    };
}
common_provider!(RootProvider_Impl);
common_provider!(ControlProvider_Impl);

impl IInvokeProvider_Impl for ControlProvider_Impl {
    fn Invoke(&self) -> Result<()> {
        self.element.request(false)
    }
}

impl IRawElementProviderFragmentRoot_Impl for RootProvider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let id = self.element.query(|s, _| {
            s.items
                .iter()
                .find(|v| {
                    let b = v.bounds;
                    x >= b.left && y >= b.top && x < b.left + b.width && y < b.top + b.height
                })
                .map(|i| i.id)
        })?;
        self.element.tree.element(id).simple().cast()
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let id = self
            .element
            .query(|s, _| s.focus)?
            .ok_or_else(Error::empty)?;
        self.element.tree.element(Some(id)).simple().cast()
    }
}
