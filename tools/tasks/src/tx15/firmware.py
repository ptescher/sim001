"""Runs the TX15's own firmware (the simulator of EdgeTX Companion) on a folder that is its SD card.

    arch -x86_64 /usr/bin/python3 firmware.py LIBRARY CARD

Companion's library is for Intel, and so is this process (Rosetta). It reads one command a line, and
answers each with one line. See firmware.rs, whose tests give the commands.

    switch N POSITION     -1 up, 0 middle, 1 down. SA to SF are 0 to 5, and the six buttons 6 to 11
    stick N VALUE         -1024 to 1024: 0 rudder, 1 throttle, 2 elevator, 3 aileron, 4 the knob S1
    start warn|quiet      switches the radio on, with the warnings of the start or without them
    channels              what the radio sends on its 16 channels, in microseconds
    screen X Y            the colour there, as red green blue
    picture FILE          the screen, 480 x 320, as three bytes a pixel
    errors                what the firmware said went wrong in the widgets, on one line
"""

import ctypes as C
import os
import sys
import threading
import time

# The firmware prints its log: the answers have the output to themselves.
answers = os.fdopen(os.dup(1), "w")
os.dup2(os.open(os.devnull, os.O_WRONLY), 1)

library, card = sys.argv[1], os.path.abspath(sys.argv[2])
fw = C.CDLL(library)
W, H = 480, 320

said = []
Trace = C.CFUNCTYPE(None, C.c_char_p)
trace = Trace(lambda s: said.append(s.decode("latin1")))
C.c_void_p.in_dll(fw, "traceCallback").value = C.cast(trace, C.c_void_p).value

sticks = (C.c_int16 * 20).in_dll(fw, "g_anas")
channels = (C.c_int16 * 32).in_dll(fw, "channelOutputs")
refresh = C.c_bool.in_dll(fw, "simuLcdRefresh")
set_switch = fw["_Z13simuSetSwitchha"]
set_switch.argtypes = [C.c_uint8, C.c_int8]
switches = [-1] * 12


def clock():
    """The radio's 10 ms interrupt. The firmware puts every switch up as it starts, so they are set
    each time."""
    due = time.time()
    while True:
        for i, position in enumerate(switches):
            set_switch(i, position)
        fw["_Z7per10msv"]()
        if refresh.value:
            refresh.value = False
            fw["lcdFlushed"]()
        due += 0.01
        time.sleep(max(0, due - time.time()))


def pixels():
    at = C.c_void_p.in_dll(fw, "simuLcdBuf").value
    # (There is no screen before the first frame.)
    return (C.c_uint16 * (W * H)).from_address(at) if at else [0] * (W * H)


def rgb(v):
    return (v >> 11) << 3, ((v >> 5) & 63) << 2, (v & 31) << 3


def answer(command, args):
    if command == "switch":
        switches[int(args[0])] = int(args[1])
    elif command == "stick":
        sticks[int(args[0])] = int(args[1])
    elif command == "start":
        fw["_Z8simuInitv"]()
        path = card.encode()
        fw["_Z9simuStartbPKcS0_"](C.c_bool(args[0] == "warn"), path, path)
        threading.Thread(target=clock, daemon=True).start()
    elif command == "channels":
        return " ".join(str(round(1500 + c * 500 / 1024)) for c in channels[:16])
    elif command == "screen":
        return "%d %d %d" % rgb(pixels()[int(args[1]) * W + int(args[0])])
    elif command == "picture":
        with open(" ".join(args), "wb") as f:
            f.write(b"".join(bytes(rgb(v)) for v in pixels()[:]))
    elif command == "errors":
        lines = "".join(said).splitlines()
        return " | ".join(l for l in lines if "/WIDGETS/" in l and "rror" in l)
    else:
        return "what is %s?" % command
    return "ok"


for line in sys.stdin:
    command, *args = line.split()
    print(answer(command, args), file=answers, flush=True)
os._exit(0)  # (The firmware's own threads never end.)
