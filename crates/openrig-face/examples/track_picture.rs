//! Tracks the face in one picture, for checking the tracker against MediaPipe on a computer
//! (`tools/check_against_mediapipe.py` runs it).
//!
//! `track_picture <LiteRT library> <face_detector.tflite> <face_landmarks_detector.tflite>
//!  <picture.i420> <width> <height> <quarter turns>`: prints the 478 points, one `x y` a line.

use openrig_face::{litert::LiteRt, Tracker, Yuv};
use std::time::Instant;

fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [library, detector, points, picture, width, height, turn] = a.as_slice() else {
        return Err("7 arguments: see the top of this file".into());
    };
    let read = |p: &String| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
    let number = |s: &String| s.parse::<usize>().map_err(|e| format!("{s}: {e}"));
    let (w, h, turn) = (number(width)?, number(height)?, number(turn)? as u8);
    let data = read(picture)?;
    let (y, uv) = data.split_at(w * h);
    let (u, v) = uv.split_at(w.div_ceil(2) * h.div_ceil(2));
    let picture = Yuv { width: w, height: h, y, y_stride: w, u, v, uv_stride: w.div_ceil(2), uv_step: 1 };

    let threads = std::env::var("THREADS").ok().and_then(|t| t.parse().ok()).unwrap_or(2);
    let mut tracker = Tracker::new(LiteRt::load(library, &read(detector)?, &read(points)?, threads)?);
    let mut face = None;
    for i in 0..10 {
        let start = Instant::now();
        face = tracker.next(&picture, turn);
        eprintln!("picture {i}: {:.1} ms, searched: {}, face: {}", start.elapsed().as_secs_f32() * 1e3, tracker.searched, face.is_some());
    }
    for [x, y] in face.ok_or("no face")?.mesh {
        println!("{x} {y}");
    }
    Ok(())
}
