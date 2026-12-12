"""Generate the original Ogg/Opus silence used by browser playback tests."""

from pathlib import Path
import struct


def page(packets, flags, granule, sequence):
    laces = bytes(len(packet) for packet in packets)
    header = (
        b"OggS"
        + bytes([0, flags])
        + struct.pack("<QII", granule, 1, sequence)
        + bytes(4)
        + bytes([len(laces)])
        + laces
    )
    data = bytearray(header + b"".join(packets))
    crc = 0
    for byte in data:
        crc ^= byte << 24
        for _ in range(8):
            crc = ((crc << 1) ^ (0x04C11DB7 if crc & 0x80000000 else 0)) & 0xFFFFFFFF
    data[22:26] = struct.pack("<I", crc)
    return data


head = b"OpusHead" + struct.pack("<BBHIhB", 1, 1, 312, 48000, 0, 0)
vendor = b"Palomar test silence"
tags = b"OpusTags" + struct.pack("<I", len(vendor)) + vendor + struct.pack("<I", 0)
Path(__file__).with_name("voice.ogg").write_bytes(
    page([head], 2, 0, 0)
    + page([tags], 0, 0, 1)
    + page([b"\xf8\xff\xfe"] * 100, 4, 96000, 2)
)
