#!/usr/bin/env python3
"""Prepare a paid entry from an immutable release's existing bootstrap HTML."""
from pathlib import Path
import argparse

def paid_entry(text):
    if '<html lang="en">' not in text or '<button id="start-button">' not in text:
        raise ValueError('Unrecognized Mirror bootstrap')
    return (text.replace('<html lang="en">', '<html lang="en" data-paid-access="required">', 1)
        .replace('A free preview of the DAW game.', 'The Mirror audio workstation in your browser.')
        .replace('Free browser preview', 'Included with your Mirror purchase')
        .replace('Desktop plug-ins and audio-file import are not available in this preview.', 'Native desktop plug-ins require a connected desktop host. Audio import runs on this device.')
        .replace('<a href="https://prismals.net">', '<a id="purchase-link" hidden href="https://prismals.net/store.html">Get Mirror</a>\n<a href="https://prismals.net">'))
if __name__ == '__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('source',type=Path);p.add_argument('destination',type=Path);a=p.parse_args()
    if a.source.resolve()==a.destination.resolve():p.error('Write a separate candidate entry before promotion')
    a.destination.write_text(paid_entry(a.source.read_text()))
