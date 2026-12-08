#!/usr/bin/env python3
"""Injeta teclas reais via /dev/uinput — validação de atalhos sem teclado físico.

Precisa do grupo `uinput` (no Fedora: `usermod -aG uinput $USER`). Serve para
testar os atalhos do compositor e a digitação no shell do Spatial Deck com o
desktop de verdade rodando.

Uso: python3 uinput-key.py KEY [KEY ...]      acorde: todas descem juntas
     python3 uinput-key.py --seq KEY [KEY ...] sequência: digitação normal
Números são códigos KEY_* do linux/input-event-codes.h (99 = KEY_SYSRQ/Print).
"""
import fcntl
import os
import struct
import sys
import time

UI_SET_EVBIT = 0x40045564
UI_SET_KEYBIT = 0x40045565
UI_DEV_SETUP = 0x405C5503
UI_DEV_CREATE = 0x5501
UI_DEV_DESTROY = 0x5502
EV_SYN = 0x00
EV_KEY = 0x01
SYN_REPORT = 0


def main() -> int:
    args = sys.argv[1:]
    sequential = "--seq" in args
    codes = [int(arg) for arg in args if arg != "--seq"] or [99]
    fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
    try:
        fcntl.ioctl(fd, UI_SET_EVBIT, EV_KEY)
        fcntl.ioctl(fd, UI_SET_EVBIT, EV_SYN)
        for code in codes:
            fcntl.ioctl(fd, UI_SET_KEYBIT, code)
        # struct uinput_setup { input_id id; char name[80]; u32 ff_effects_max; }
        setup = struct.pack("HHHH80sI", 0x03, 0x1D6B, 0x0001, 1, b"spatial-deck-injector", 0)
        fcntl.ioctl(fd, UI_DEV_SETUP, setup)
        fcntl.ioctl(fd, UI_DEV_CREATE)
        time.sleep(0.4)  # libinput/KWin precisam ver o dispositivo

        def emit(event_type: int, code: int, value: int) -> None:
            # struct input_event { timeval time; u16 type; u16 code; s32 value; }
            os.write(fd, struct.pack("llHHi", 0, 0, event_type, code, value))

        if sequential:
            # Digitação: uma tecla por vez (pressiona e solta).
            for code in codes:
                emit(EV_KEY, code, 1)
                emit(EV_SYN, SYN_REPORT, 0)
                time.sleep(0.03)
                emit(EV_KEY, code, 0)
                emit(EV_SYN, SYN_REPORT, 0)
                time.sleep(0.03)
        else:
            # Acorde: todas as teclas descem juntas e sobem depois
            # (pressionar e soltar uma a uma solta o modificador antes).
            for code in codes:
                emit(EV_KEY, code, 1)
                emit(EV_SYN, SYN_REPORT, 0)
            time.sleep(0.05)
            for code in reversed(codes):
                emit(EV_KEY, code, 0)
                emit(EV_SYN, SYN_REPORT, 0)
            time.sleep(0.05)
        time.sleep(0.3)
    finally:
        fcntl.ioctl(fd, UI_DEV_DESTROY)
        os.close(fd)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
