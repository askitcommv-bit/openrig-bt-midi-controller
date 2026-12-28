"""Compares openrig-face's tracker with MediaPipe's own Face Landmarker on one photo.

    python tools/check_against_mediapipe.py <photo> <folder with face_landmarker.task and the .tflite files>

Needs `pip install mediapipe opencv-python` and a built example:
    cargo build --release -p openrig-face --features litert --example track_picture
The Python package's own library runs the models here, through the same C interface as the phone's.
Prints how far the points are apart, as a share of the distance between the eyes, for the photo
turned by 0, 1, 2 and 3 quarter turns (as a phone's camera delivers it), and tilted by 25 degrees.
"""
import pathlib
import subprocess
import sys
import tempfile

import cv2
import mediapipe as mp
import numpy as np

HERE = pathlib.Path(__file__).resolve().parent
EXE = HERE.parents[2] / "target/release/examples/track_picture.exe"
LIBRARY = pathlib.Path(mp.__file__).parent / "tasks/c/libmediapipe.dll"


def reference(rgb, task):
    vision = mp.tasks.vision
    options = vision.FaceLandmarkerOptions(base_options=mp.tasks.BaseOptions(model_asset_path=str(task)))
    with vision.FaceLandmarker.create_from_options(options) as landmarker:
        found = landmarker.detect(mp.Image(image_format=mp.ImageFormat.SRGB, data=rgb)).face_landmarks
    h, w = rgb.shape[:2]
    return np.array([[p.x * w, p.y * h] for p in found[0]])


def full_range_i420(rgb):
    """YUV the way phone cameras deliver it (JFIF, full range)."""
    ycc = cv2.cvtColor(rgb, cv2.COLOR_RGB2YCrCb)
    small = cv2.resize(ycc, (rgb.shape[1] // 2, rgb.shape[0] // 2), interpolation=cv2.INTER_AREA)
    return ycc[..., 0].tobytes() + small[..., 2].tobytes() + small[..., 1].tobytes()


def ours(rgb, turn, models, folder):
    # Turned back by `turn` quarter turns, so the tracker has to turn it upright again.
    raw = np.ascontiguousarray(np.rot90(rgb, turn))
    path = pathlib.Path(folder) / "picture.i420"
    path.write_bytes(full_range_i420(raw))
    args = [EXE, LIBRARY, models / "face_detector.tflite", models / "face_landmarks_detector.tflite", path, raw.shape[1], raw.shape[0], turn]
    run = subprocess.run([str(a) for a in args], capture_output=True, text=True, timeout=60)
    if run.returncode:
        raise SystemExit(run.stderr)
    steady = run.stderr.strip().splitlines()[-1].split(",")[0]
    return np.array([[float(v) for v in line.split()] for line in run.stdout.splitlines()]), steady


def measures(p):
    mouth = np.linalg.norm(p[13] - p[14]) / np.linalg.norm(p[9] - p[2])
    tilt = np.degrees(np.arctan2(*(p[263] - p[33])[::-1]))
    return f"mouth {mouth:.3f}, tilt {tilt:+.1f} degrees"


def main():
    photo, models = sys.argv[1], pathlib.Path(sys.argv[2])
    rgb = cv2.cvtColor(cv2.imread(photo), cv2.COLOR_BGR2RGB)
    h, w = (n // 2 * 2 for n in rgb.shape[:2])
    rgb = np.ascontiguousarray(rgb[:h, :w])
    tilted = cv2.warpAffine(rgb, cv2.getRotationMatrix2D((w / 2, h / 2), 25, 1), (w, h))
    with tempfile.TemporaryDirectory() as folder:
        for name, picture, turns in (("photo", rgb, range(4)), ("photo tilted 25 degrees", tilted, (0, 1))):
            want = reference(picture, models / "face_landmarker.task")
            eyes = np.linalg.norm(want[33] - want[263])
            print(f"{name}: MediaPipe {measures(want)}")
            for turn in turns:
                got, steady = ours(picture, turn, models, folder)
                apart = np.linalg.norm(got - want, axis=1) / eyes * 100
                print(f"  {turn} turns: {measures(got)}; points apart {apart.mean():.2f}% on average, {apart.max():.2f}% at most ({steady})")


if __name__ == "__main__":
    main()
