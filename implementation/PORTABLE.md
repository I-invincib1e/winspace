# INV Island for Windows 11 x64

## Start and exit

1. Extract the entire ZIP to a writable folder. Run inv-island.exe as a normal user. The island starts manually, with one tray icon. A second launch closes itself.
2. Look at the top centre of the primary screen. Exit full screen if the island is hidden. Use the INV Island tray menu to show it again, hide it for ten minutes, or exit.
3. Hover to expand. Click the body to pin it. Click again or outside to close. Windows chooses the player. Missing artwork uses a placeholder. A greyed control is unavailable for that player.
4. Start a 25-minute focus timer from the expanded view. Pause, resume or cancel there. When it finishes, select Done or +5 min. After eight seconds the alert shrinks to a completion mark. Exit clears the timer.

The ring shows how much of the current focus interval remains. Two bars inside the ring mean the timer is paused. The media button controls the player independently.

## Keyboard and motion

Choose Keyboard controls from the tray. Tab and Shift+Tab move between available buttons, Enter or Space activates one, and Escape closes the controls and returns focus. Windows animation preferences take priority. The Monochrome preset uses instant transitions.

## Appearance and recovery

Obsidian uses a dark translucent surface with a subtle tint from the current cover. Monochrome uses an opaque black background, white controls and no artwork. A custom palette with limited contrast also uses a solid background for legibility.

Use the tray to choose Obsidian or Monochrome. Open skin folder takes you to %LOCALAPPDATA%\INVIsland\skins. Edit the selected folder's skin.toml and save. The copies in this ZIP are reference files. The running app watches the local copies.

For a horizontal shift, edit offset_x. Positive values move the island to the right. Set show_artwork to false for more title space. Colours use #RRGGBB. Keep text contrast at least 4.5 to 1. Use a radius from 0 to 32 and duration_ms from 0 to 400.

A rejected edit keeps the last good appearance. Check the tray for the key or line, fix the local file and save again. On a bad first load the embedded default appears. Restore default skin selects Obsidian and saves a modified Obsidian file as skin.toml.bak.N before restoring it. For Monochrome, copy the supplied reference file over its local file after backing up your edits.

## Remove or replace

Choose Exit in the tray before deleting or replacing the extracted folder. No installer or startup registration is required. Local skins stay in %LOCALAPPDATA%\INVIsland\skins. To reset all settings, back up custom files and remove that skins folder while the app is closed.

This is a release candidate for local testing. The app reads Windows media session data in memory. Test tracks and personal media are not bundled.
