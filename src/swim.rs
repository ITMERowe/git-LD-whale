//! Koi-style swimming for the top view: the day's behavior and where the whale is in each frame.
//! Adapted from git-koi's `behavior.rs` and `motion.rs`
//! (https://github.com/yalongwastaken/git-koi, MIT License, Copyright (c) 2026 Anthony Yalong).

use std::f64::consts::{PI, TAU};

use crate::history::AccountSnapshot;

/// One movement per run.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Behavior {
    /// Sits low in the water, blue-tinted, barely moving.
    DeepRest,
    /// Hovers in place a little deeper, swinging and drifting slowly.
    Rest,
    /// Hovers at the surface while ripples spread from the head.
    SurfaceFeeding,
    /// Two fast laps of strong bursts and glides.
    Dart,
    /// One slow lap; the everyday swim.
    Cruise,
}

/// Choose the day's movement; the first matching rule wins. git-koi reads the daily calendar,
/// but the snapshot here keeps only the streaks and the month's count, so the same order of
/// rules runs on those: a quiet month rests deep, a broken streak rests, the first day back
/// feeds at the surface, a week-long streak darts, and anything else cruises.
pub fn select_behavior(snapshot: &AccountSnapshot) -> Behavior {
    if snapshot.current_streak == 0 && snapshot.monthly_contributions == 0 {
        Behavior::DeepRest
    } else if snapshot.current_streak == 0 {
        Behavior::Rest
    } else if snapshot.current_streak == 1 {
        Behavior::SurfaceFeeding
    } else if snapshot.current_streak >= 7 {
        Behavior::Dart
    } else {
        Behavior::Cruise
    }
}

/// Where the whale is in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Course {
    /// Clockwise around the pond center; the body's middle is at this angle, measured clockwise
    /// on screen from the right. Loops start at the top.
    Lap { angle_radians: f64 },
    /// In place, facing right turned by the heading, moved by the drift in native pixels.
    Hover {
        heading_radians: f64,
        drift_pixels: [f64; 2],
    },
}

/// What the top view needs for one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swim {
    pub course: Course,
    /// How far under the water, from zero at the surface to one.
    pub depth: f64,
    /// Body waves per loop, as a multiple of the base swim.
    pub wave_speed: u32,
    /// Where the feeding ripples are in their cycle, from zero up to one.
    pub feeding_phase: Option<f64>,
}

/// The numbers behind one kind of lap swimming, in frames of the whole loop.
struct LapStyle {
    laps: f64,
    strokes: f64,
    /// Share of each stroke spent beating; the rest is a glide.
    stroke_share: f64,
    /// Lap speed peaks this share of a stroke after the beat.
    speed_lag: f64,
    glide_speed: f64,
    stroke_speed_gain: f64,
}

const CRUISE: LapStyle = LapStyle {
    laps: 1.0,
    strokes: 2.0,
    stroke_share: 0.55,
    speed_lag: 0.1,
    glide_speed: 0.75,
    stroke_speed_gain: 0.5,
};

const DART: LapStyle = LapStyle {
    laps: 2.0,
    strokes: 4.0,
    stroke_share: 0.35,
    speed_lag: 0.1,
    glide_speed: 0.35,
    stroke_speed_gain: 2.2,
};

const REST_DEPTH: f64 = 0.22;
const DEEP_REST_DEPTH: f64 = 0.5;
const FEEDING_CYCLES_PER_LOOP: f64 = 3.0;

/// Beat strength at a point of a cycle: a smooth beat over its first part, then a glide.
fn beat(cycle_fraction: f64, beat_share: f64) -> f64 {
    let f = cycle_fraction.rem_euclid(1.0);
    if f < beat_share {
        (PI * f / beat_share).sin()
    } else {
        0.0
    }
}

impl LapStyle {
    /// The lap angle at a frame: speed rises after each beat and coasts through the glide, and
    /// speeds are rescaled so the loop covers exactly its laps and closes seamlessly.
    fn angle(&self, frame: u32, loop_frames: u32) -> f64 {
        let speed = |f: u32| {
            let stroke_fraction = f64::from(f) * self.strokes / f64::from(loop_frames);
            self.glide_speed
                + self.stroke_speed_gain * beat(stroke_fraction - self.speed_lag, self.stroke_share)
        };
        let total: f64 = (0..loop_frames).map(speed).sum();
        let covered: f64 = (0..frame).map(speed).sum();
        -PI / 2.0 + TAU * self.laps * covered / total
    }
}

/// The swim for a frame of a `loop_frames` loop.
pub fn swim_at(behavior: Behavior, frame: u32, loop_frames: u32) -> Swim {
    let frame = frame % loop_frames;
    let loop_turn = TAU * f64::from(frame) / f64::from(loop_frames);
    let hover = |swing: f64, drift: [f64; 2], sink: f64| Course::Hover {
        heading_radians: swing * loop_turn.sin(),
        drift_pixels: [
            -drift[0] * loop_turn.sin(),
            sink - drift[1] * (2.0 * loop_turn + 1.0).sin(),
        ],
    };
    match behavior {
        Behavior::Cruise | Behavior::Dart => {
            let style = if behavior == Behavior::Dart {
                &DART
            } else {
                &CRUISE
            };
            Swim {
                course: Course::Lap {
                    angle_radians: style.angle(frame, loop_frames),
                },
                depth: 0.0,
                wave_speed: if behavior == Behavior::Dart { 2 } else { 1 },
                feeding_phase: None,
            }
        }
        Behavior::Rest => Swim {
            course: hover(0.1, [6.0, 4.0], 0.0),
            depth: REST_DEPTH,
            wave_speed: 1,
            feeding_phase: None,
        },
        Behavior::SurfaceFeeding => Swim {
            course: hover(0.1, [6.0, 4.0], 0.0),
            depth: 0.0,
            wave_speed: 1,
            feeding_phase: Some(
                (FEEDING_CYCLES_PER_LOOP * f64::from(frame) / f64::from(loop_frames)).fract(),
            ),
        },
        Behavior::DeepRest => Swim {
            course: hover(0.05, [3.0, 2.0], 8.0),
            depth: DEEP_REST_DEPTH,
            wave_speed: 1,
            feeding_phase: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laps_start_at_the_top_and_close_seamlessly() {
        for (style, laps) in [(&CRUISE, 1.0), (&DART, 2.0)] {
            let start = style.angle(0, 225);
            assert!((start + PI / 2.0).abs() < 1e-9);
            let end = style.angle(225, 225);
            assert!((end - start - TAU * laps).abs() < 1e-9);
        }
    }

    #[test]
    fn lap_angle_only_moves_forward() {
        let angles: Vec<f64> = (0..225).map(|f| DART.angle(f, 225)).collect();
        assert!(angles.windows(2).all(|w| w[1] > w[0]));
    }
}
