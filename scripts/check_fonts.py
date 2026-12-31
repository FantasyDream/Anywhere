"""Reject the retired TrueType payloads in packaged desktop executables."""
import mmap
from pathlib import Path
import sys


def check_fonts(executable: Path) -> None:
    # SFNT headers through the first table tag, shared across all four
    # Noto weights. Match binary data, not ordinary font-family strings.
    headers = {
        'Noto Sans SC': bytes.fromhex('00010000001101000004001042415345'),
        'Fira Mono': bytes.fromhex('00010000001201000004002044534947'),
    }
    with executable.open('rb') as stream, mmap.mmap(
            stream.fileno(), 0, access=mmap.ACCESS_READ) as binary:
        for family, header in headers.items():
            if binary.find(header) >= 0 and binary.find(
                    family.encode('utf-16-be')) >= 0:
                raise ValueError(f'{executable} embeds {family}')


if __name__ == '__main__':
    try:
        check_fonts(Path(sys.argv[1]))
    except ValueError as error:
        sys.exit(str(error))
