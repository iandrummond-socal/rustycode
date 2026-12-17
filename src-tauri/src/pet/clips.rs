//! The pet's art: the embedded "Ember" atlas, the clip table and frame timing (DESIGN CONTRACTS, "Clips").
//! The atlas is drawn by `scripts/make-pet.swift`; rerun it rather than editing the PNG by hand.

use std::time::Duration;

use super::reduce::Pose;

/// Atlas size in pixels: 4 columns by 5 rows of 128 px cells.
pub const ATLAS_WIDTH: u32 = 512;
pub const ATLAS_HEIGHT: u32 = 640;
pub const CELL: u32 = 128;
pub const COLUMNS: u32 = 4;
pub const ROWS: u32 = 5;
/// Where the robot's feet sit, from a cell's top left, so every frame lines up when it changes.
pub const FOOT_ANCHOR: (u32, u32) = (64, 116);

/// The atlas PNG, compiled in so the pet never reads a file at run time.
pub static ATLAS_PNG: &[u8] = include_bytes!("../../assets/pet/ember.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clip {
    Idle,
    Work,
    Wait,
    Error,
    Celebrate,
}

impl Clip {
    pub const ALL: [Clip; 5] = [Clip::Idle, Clip::Work, Clip::Wait, Clip::Error, Clip::Celebrate];

    /// The clip that draws a reducer pose; the two enums are kept apart so the reducer knows nothing of art.
    pub fn for_pose(pose: Pose) -> Clip {
        match pose {
            Pose::Idle => Clip::Idle,
            Pose::Work => Clip::Work,
            Pose::Wait => Clip::Wait,
            Pose::Error => Clip::Error,
            Pose::Celebrate => Clip::Celebrate,
        }
    }

    /// The atlas row that holds this clip's frames.
    pub fn row(self) -> u32 {
        match self {
            Clip::Idle => 0,
            Clip::Work => 1,
            Clip::Wait => 2,
            Clip::Error => 3,
            Clip::Celebrate => 4,
        }
    }

    /// How long each of the four frames shows, in milliseconds.
    pub fn frame_ms(self) -> [u64; COLUMNS as usize] {
        match self {
            Clip::Idle => [2400, 100, 120, 1800],
            Clip::Work => [180, 180, 180, 180],
            Clip::Wait => [700, 200, 700, 200],
            Clip::Error => [220, 220, 220, 220],
            Clip::Celebrate => [180, 210, 230, 280],
        }
    }

    /// Error and celebrate play once and hold their last frame.
    pub fn loops(self) -> bool {
        !matches!(self, Clip::Error | Clip::Celebrate)
    }

    /// The single frame shown when Reduce Motion is on.
    pub fn still_frame(self) -> u32 {
        match self {
            Clip::Idle | Clip::Work => 0,
            Clip::Wait => 1,
            Clip::Celebrate => 2,
            Clip::Error => 3,
        }
    }

    /// One full pass through the clip.
    pub fn duration(self) -> Duration {
        Duration::from_millis(self.frame_ms().iter().sum())
    }
}

/// Which column shows `elapsed` after the clip started, and how long until the next frame change.
/// `None` means the picture will not change again: a non-looping clip has reached its held last frame.
pub fn frame_at(clip: Clip, elapsed: Duration) -> (u32, Option<Duration>) {
    let total = clip.duration();
    // Nanoseconds keep the sub-millisecond part, so a timer woken at the deadline lands on the new frame.
    let t = if clip.loops() { Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64) } else { elapsed };
    let mut end = Duration::ZERO;
    for (column, len) in clip.frame_ms().into_iter().enumerate() {
        end += Duration::from_millis(len);
        if t < end {
            let held = column + 1 == COLUMNS as usize && !clip.loops();
            return (column as u32, if held { None } else { Some(end - t) });
        }
    }
    // Past the end of a non-looping clip: hold the last frame.
    (COLUMNS - 1, None)
}

/// The top-left pixel of a frame's cell in the atlas.
pub fn cell_origin(clip: Clip, column: u32) -> (u32, u32) {
    (column.min(COLUMNS - 1) * CELL, clip.row() * CELL)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn decode() -> (png::OutputInfo, Vec<u8>) {
        let decoder = png::Decoder::new(std::io::Cursor::new(ATLAS_PNG));
        let mut reader = decoder.read_info().expect("atlas header");
        let mut buf = vec![0; reader.output_buffer_size().expect("atlas size")];
        let info = reader.next_frame(&mut buf).expect("atlas pixels");
        buf.truncate(info.buffer_size());
        (info, buf)
    }

    fn alpha(buf: &[u8], x: u32, y: u32) -> u8 {
        buf[((y * ATLAS_WIDTH + x) * 4 + 3) as usize]
    }

    #[test]
    fn the_grid_fills_the_atlas_and_each_clip_has_its_own_row() {
        assert_eq!(CELL * COLUMNS, ATLAS_WIDTH);
        assert_eq!(CELL * ROWS, ATLAS_HEIGHT);
        let rows: Vec<u32> = Clip::ALL.iter().map(|c| c.row()).collect();
        assert_eq!(rows, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn the_atlas_decodes_to_512_by_640_with_alpha() {
        let (info, buf) = decode();
        assert_eq!((info.width, info.height), (ATLAS_WIDTH, ATLAS_HEIGHT));
        assert_eq!(info.color_type, png::ColorType::Rgba);
        assert_eq!(info.bit_depth, png::BitDepth::Eight);
        assert_eq!(buf.len(), (ATLAS_WIDTH * ATLAS_HEIGHT * 4) as usize);
        assert!(buf.chunks(4).any(|p| p[3] == 0), "the background must be transparent");
    }

    #[test]
    fn every_cell_has_visible_pixels() {
        let (_, buf) = decode();
        for clip in Clip::ALL {
            for column in 0..COLUMNS {
                let (x0, y0) = cell_origin(clip, column);
                let visible = (y0..y0 + CELL).flat_map(|y| (x0..x0 + CELL).map(move |x| (x, y))).filter(|&(x, y)| alpha(&buf, x, y) > 0).count();
                assert!(visible > 500, "{clip:?} frame {column} has only {visible} visible pixels");
            }
        }
    }

    #[test]
    fn every_cell_keeps_a_transparent_2px_border_so_cells_cannot_bleed() {
        let (_, buf) = decode();
        for clip in Clip::ALL {
            for column in 0..COLUMNS {
                let (x0, y0) = cell_origin(clip, column);
                for d in 0..CELL {
                    for b in 0..2 {
                        for (x, y) in [(x0 + d, y0 + b), (x0 + d, y0 + CELL - 1 - b), (x0 + b, y0 + d), (x0 + CELL - 1 - b, y0 + d)] {
                            assert_eq!(alpha(&buf, x, y), 0, "{clip:?} frame {column} draws on its border at ({x}, {y})");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_frame_stands_on_the_foot_anchor() {
        // The lowest drawn row of each grounded frame ends exactly at the anchor; the hop's airborne frame is higher.
        let (_, buf) = decode();
        for clip in Clip::ALL {
            for column in 0..COLUMNS {
                let (x0, y0) = cell_origin(clip, column);
                let bottom = (y0..y0 + CELL).rev().find(|&y| (x0..x0 + CELL).any(|x| alpha(&buf, x, y) > 0)).unwrap() - y0 + 1;
                if clip == Clip::Celebrate && column == 1 {
                    assert!(bottom < FOOT_ANCHOR.1, "the hop must leave the ground");
                } else {
                    assert_eq!(bottom, FOOT_ANCHOR.1, "{clip:?} frame {column}");
                }
            }
        }
    }

    #[test]
    fn frames_change_at_each_boundary() {
        for clip in Clip::ALL {
            let mut start = 0;
            for (column, len) in clip.frame_ms().into_iter().enumerate() {
                let column = column as u32;
                let last = column == COLUMNS - 1;
                let held = last && !clip.loops();
                assert_eq!(frame_at(clip, ms(start)), (column, if held { None } else { Some(ms(len)) }), "{clip:?} start of {column}");
                assert_eq!(frame_at(clip, ms(start + len - 1)), (column, if held { None } else { Some(ms(1)) }), "{clip:?} end of {column}");
                start += len;
            }
        }
    }

    #[test]
    fn looping_clips_wrap_to_the_first_frame() {
        for clip in Clip::ALL.into_iter().filter(|c| c.loops()) {
            let total = clip.duration();
            assert_eq!(frame_at(clip, total), (0, Some(ms(clip.frame_ms()[0]))));
            assert_eq!(frame_at(clip, total * 7 + ms(1)), (0, Some(ms(clip.frame_ms()[0] - 1))));
        }
        assert_eq!(frame_at(Clip::Idle, ms(2400)), (1, Some(ms(100))));
    }

    #[test]
    fn a_non_looping_clip_ends_with_no_next_deadline() {
        for clip in [Clip::Error, Clip::Celebrate] {
            assert!(!clip.loops());
            let total = clip.duration();
            assert_eq!(frame_at(clip, total), (3, None));
            assert_eq!(frame_at(clip, total * 50), (3, None));
            assert_eq!(frame_at(clip, Duration::MAX), (3, None));
        }
    }

    #[test]
    fn sub_millisecond_time_still_counts_down_to_the_boundary() {
        assert_eq!(frame_at(Clip::Work, Duration::from_micros(179_500)), (0, Some(Duration::from_micros(500))));
    }

    #[test]
    fn celebrate_lasts_exactly_as_long_as_the_reducers_hop() {
        assert_eq!(Clip::Celebrate.duration(), super::super::reduce::CELEBRATE);
    }

    #[test]
    fn still_frames_and_poses_match_the_table() {
        let stills: Vec<u32> = Clip::ALL.iter().map(|c| c.still_frame()).collect();
        assert_eq!(stills, vec![0, 0, 1, 3, 2]);
        assert_eq!(Clip::for_pose(Pose::Wait), Clip::Wait);
        assert_eq!(Clip::for_pose(Pose::Celebrate), Clip::Celebrate);
        assert_eq!(cell_origin(Clip::Error, 2), (256, 384));
    }
}
