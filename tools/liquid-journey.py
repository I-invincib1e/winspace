"""Package actual Rust --liquid test frames. Requires Pillow and imageio-ffmpeg."""
import struct
import subprocess
import sys
from pathlib import Path

import imageio_ffmpeg
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "target" / "liquid-journey"
DEST = ROOT / "docs" / "evidence" / "liquid" / "journey"
# Sample actual frames at the onset, bridge, release and settled phases.
STILLS = {
    0: "Dormant", 39: "Music arrives", 84: "Now playing", 112: "Hover",
    152: "Player", 167: "Focus starts", 172: "Liquid bridge", 196: "Separated",
    240: "Two activities", 267: "Timer opening", 284: "Focus controls", 345: "Last second",
    364: "Rejoining", 369: "Surface tension", 405: "Focus complete", 474: "Music alone",
    487: "Playback ends", 545: "Dormant",
}


def load_font(size: int):
    for candidate in ("segoeui.ttf", r"C:\Windows\Fonts\segoeui.ttf"):
        try:
            return ImageFont.truetype(candidate, size)
        except OSError:
            continue
    return ImageFont.load_default()


def read_frames(dpi):
    bgra_path = SOURCE / f"journey-{dpi}.bgra"
    if not bgra_path.is_file():
        raise FileNotFoundError(
            f"Missing journey frames at {bgra_path}; run `music_focus_journey` with INV_LIQUID_JOURNEY set first."
        )
    # GDI stores premultiplied BGRA. Preserve integer screen positions and native pixel size.
    with bgra_path.open("rb") as stream:
        while header := stream.read(16):
            x, y, w, h = struct.unpack("<4i", header)
            raw = stream.read(w * h * 4)
            surface = Image.frombytes("RGBA", (w, h), raw, "raw", "BGRa")
            frame = Image.new("RGB", (640 * dpi // 96, 208 * dpi // 96), "#454e60")
            offset = (x + 240 * dpi // 96, y + 18 * dpi // 96)
            bbox = surface.getbbox()
            if bbox is None:
                raise RuntimeError(f"Empty transparent frame encountered at DPI {dpi}")
            left, top, right, bottom = bbox
            assert 0 <= left + offset[0] < right + offset[0] <= frame.width
            assert 0 <= top + offset[1] < bottom + offset[1] <= frame.height
            frame.paste(surface, offset, surface)
            yield frame


def generate(dpi):
    percent = dpi * 100 // 96
    name = DEST / f"liquid-{percent}"
    width, height = 640 * dpi // 96, 208 * dpi // 96
    sheet = Image.new("RGB", (width * 2 + 3, (height + 32) * (len(STILLS) // 2)), "#151920")
    label = ImageDraw.Draw(sheet)
    font = load_font(15)
    # Encode once. Retiming the same frames avoids synthesis or additional compression.
    ffmpeg = imageio_ffmpeg.get_ffmpeg_exe()
    normal = f"{name}-1x.mp4"
    slow = f"{name}-0.25x.mp4"
    command = [
        ffmpeg, "-loglevel", "error", "-y", "-f", "rawvideo",
        "-pix_fmt", "rgb24", "-video_size", f"{width}x{height}",
        "-framerate", "60", "-i", "-", "-an", "-vcodec", "libx264",
        "-bf", "0", "-preset", "fast", "-crf", "14", "-pix_fmt", "yuv420p",
        "-movflags", "+faststart", normal,
    ]
    still_keys = list(STILLS)
    with subprocess.Popen(command, stdin=subprocess.PIPE) as encoder:
        count = 0
        for i, frame in enumerate(read_frames(dpi)):
            if i in STILLS:
                k = still_keys.index(i)
                x, y = (k % 2) * (width + 3), (k // 2) * (height + 32)
                sheet.paste(frame, (x, y + 32))
                label.text(
                    (x + 12, y + 5),
                    f"{i / 60:05.2f} s    {STILLS[i]}    /    {percent}% DPI",
                    font=font,
                    fill="#dce2ed",
                )
            encoder.stdin.write(frame.tobytes())
            count += 1
        encoder.stdin.close()
        if encoder.wait() or count != 552:
            raise RuntimeError(f"Failed to encode {count} frames")
    sheet.save(f"{name}.png")
    subprocess.run(
        [
            ffmpeg, "-loglevel", "error", "-y", "-i", normal, "-c", "copy",
            "-bsf:v", "setts=pts=4*PTS:dts=4*DTS:duration=4*DURATION",
            "-movflags", "+faststart", slow,
        ],
        check=True,
    )
    for path in (normal, slow):
        print(Path(path).name, imageio_ffmpeg.count_frames_and_secs(path))


if __name__ == "__main__":
    DEST.mkdir(parents=True, exist_ok=True)
    for scale in (map(int, sys.argv[1:]) if len(sys.argv) > 1 else (96, 120, 144)):
        generate(scale)
