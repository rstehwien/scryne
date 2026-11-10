# x11-shot.py OUT TITLE: saves the X11 window named TITLE (or with the id
# TITLE, when it starts with 0x) on $DISPLAY, with its child windows so
# native web views show, to OUT, by XGetImage on the window itself. For the
# probes' PROBE_SHOT; needs xwininfo and Pillow.
import ctypes, ctypes.util, os, re, subprocess, sys
from PIL import Image
out, title = sys.argv[1], sys.argv[2]
display = os.environ.get("DISPLAY", ":0").encode()
which = ["-id", title] if title.startswith("0x") else ["-name", title]
info = subprocess.run(["xwininfo", "-display", display.decode(), *which], capture_output=True, text=True, check=True).stdout
wid = int(re.search(r"Window id: (0x[0-9a-f]+)", info).group(1), 16)
w = int(re.search(r"Width:\s+(\d+)", info).group(1)); h = int(re.search(r"Height:\s+(\d+)", info).group(1))
x = ctypes.cdll.LoadLibrary(ctypes.util.find_library("X11"))
x.XOpenDisplay.restype = ctypes.c_void_p
x.XGetImage.restype = ctypes.c_void_p
x.XGetImage.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_int, ctypes.c_uint, ctypes.c_uint, ctypes.c_ulong, ctypes.c_int]
d = x.XOpenDisplay(display)
class XImage(ctypes.Structure):
    _fields_ = [("width", ctypes.c_int), ("height", ctypes.c_int), ("xoffset", ctypes.c_int), ("format", ctypes.c_int),
                ("data", ctypes.POINTER(ctypes.c_char)), ("byte_order", ctypes.c_int), ("bitmap_unit", ctypes.c_int),
                ("bitmap_bit_order", ctypes.c_int), ("bitmap_pad", ctypes.c_int), ("depth", ctypes.c_int),
                ("bytes_per_line", ctypes.c_int), ("bits_per_pixel", ctypes.c_int)]
img = x.XGetImage(d, wid, 0, 0, w, h, 0xFFFFFFFF, 2)
if not img:
    sys.exit("XGetImage failed")
im = XImage.from_address(img)
raw = ctypes.string_at(im.data, im.bytes_per_line * im.height)
Image.frombuffer("RGB", (w, h), raw, "raw", "BGRX", im.bytes_per_line, 1).save(out)
print(out, w, h, im.depth)
