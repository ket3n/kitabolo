"""Packs saved pages and sounds into web/saved, so the example scenes open without Sarvam.

Use: python tools/ship.py data/saved
"""

import array
import json
import shutil
import subprocess
import sys
import wave
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

LOUD = 500
SHIPPED = Path(__file__).parent.parent / "web" / "saved"


def spoken_part(path):
    with wave.open(str(path)) as sound:
        rate = sound.getframerate()
        samples = array.array("h", sound.readframes(sound.getnframes()))
    loud = [n for n, value in enumerate(samples) if abs(value) > LOUD]
    return [round(loud[0] / rate, 3), round(loud[-1] / rate, 3)] if loud else [0, 0]


def ship(path):
    if path.suffix == ".json":
        shutil.copy(path, SHIPPED)
        return
    (SHIPPED / f"{path.stem}.json").write_text(json.dumps(spoken_part(path)))
    target = SHIPPED / f"{path.stem}.mp3"
    subprocess.run(
        [
            "ffmpeg",
            "-loglevel",
            "error",
            "-y",
            "-i",
            path,
            "-ac",
            "1",
            "-b:a",
            "32k",
            target,
        ],
        check=True,
    )


if __name__ == "__main__":
    SHIPPED.mkdir(exist_ok=True)
    files = [
        path for path in Path(sys.argv[1]).iterdir() if path.suffix in (".json", ".wav")
    ]
    with ThreadPoolExecutor() as pool:
        list(pool.map(ship, files))
    print(f"{len(files)} files are ready in {SHIPPED}")
