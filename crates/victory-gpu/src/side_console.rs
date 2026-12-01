//! The side console: a green-on-black "terminal" at the right edge of the
//! picture with the run's live numbers (frame rate and time, draws, video
//! memory, the texture pool, tiles, texture uploads) and the latest
//! warnings, so a lag or a black wall can be read off the screen while
//! playing.
//!
//! - **`F8`** shows and hides it while the game window has the focus (in
//!   every build; nothing to set).
//! - `VICTORY_CONSOLE=1` (or `right`) shows it from the start, `left` puts
//!   it at the left edge; `VICTORY_CONSOLE_SCALE=2` doubles its dots
//!   (default: 1 below 1800 lines, 2 from there).
//!
//! What it costs: hidden, a frame asks for F8's state and nothing more.
//! Shown, the text is made again twice a second into one of four small
//! upload buffers (system memory, under 1 MB in all), and each frame
//! records one `CopyTextureRegion` of the box onto the swap chain's buffer:
//! no memory on the card and no draw. Its last line shows what it took of
//! a frame on the presenting thread.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F8};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::fps_hud::{bpp, encode_pixel, glyph};
use crate::host::Host;

/// How often the numbers change.
const EVERY: Duration = Duration::from_millis(500);
/// Upload buffers written in turn: the card reads the others, at least a
/// second old.
const UPLOADS: usize = 4;

/// A character's dots, and with the space beside and below it.
const GLYPH: (u32, u32) = (5, 7);
const CELL: (u32, u32) = (6, 9);
const COLUMNS: u32 = 50;
const LINES: usize = 18;
/// Dots between the rim and the text.
const PAD: u32 = 4;
/// Pixels between the box and the picture's edge.
const MARGIN: u32 = 12;
/// Warnings listed.
const WARNINGS: usize = 5;

/// A line's colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ink {
    Title,
    Text,
    Dim,
    Hot,
    Error,
}

const fn rgb(ink: Ink) -> [u8; 3] {
    match ink {
        Ink::Title => [170, 255, 200],
        Ink::Text => [64, 255, 128],
        Ink::Dim => [40, 150, 88],
        Ink::Hot => [255, 196, 64],
        Ink::Error => [255, 92, 80],
    }
}

/// The background's two rows (scan lines) and the rim.
const BACK: [[u8; 3]; 2] = [[4, 14, 8], [2, 8, 5]];
const RIM: [u8; 3] = [30, 120, 64];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Right,
    Left,
}

/// `VICTORY_CONSOLE`: shown at the start, and where.
fn asked() -> (bool, Side) {
    static ASKED: OnceLock<(bool, Side)> = OnceLock::new();
    *ASKED.get_or_init(|| parse(std::env::var("VICTORY_CONSOLE").ok().as_deref()))
}

fn parse(value: Option<&str>) -> (bool, Side) {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "true" | "right") => (true, Side::Right),
        Some("left") => (true, Side::Left),
        _ => (false, Side::Right),
    }
}

fn shown() -> &'static AtomicBool {
    static SHOWN: OnceLock<AtomicBool> = OnceLock::new();
    SHOWN.get_or_init(|| AtomicBool::new(asked().0))
}

/// F8 went down since the last call, with one of our windows in front.
fn pressed() -> bool {
    static DOWN: AtomicBool = AtomicBool::new(false);
    // SAFETY: a plain query.
    let down = unsafe { GetAsyncKeyState(i32::from(VK_F8)) } < 0;
    if DOWN.swap(down, Ordering::Relaxed) || !down {
        return false;
    }
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// Dots of the box.
const fn dots() -> (u32, u32) {
    (
        COLUMNS * CELL.0 + 2 * PAD,
        LINES as u32 * CELL.1 + 2 * PAD - 2,
    )
}

fn scale(height: u32) -> u32 {
    static ASKED: OnceLock<Option<u32>> = OnceLock::new();
    let asked = *ASKED.get_or_init(|| {
        std::env::var("VICTORY_CONSOLE_SCALE")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .map(|s: u32| s.clamp(1, 4))
    });
    asked.unwrap_or(if height >= 1800 { 2 } else { 1 })
}

/// The box as rows of `pitch` bytes of `format`.
fn painted(lines: &[(Ink, String)], scale: u32, format: DXGI_FORMAT, pitch: usize) -> Vec<u8> {
    let bytes = bpp(format).unwrap_or(4);
    let encode = |c: [u8; 3]| {
        let mut px = [0u8; 8];
        encode_pixel(format, c, &mut px);
        px
    };
    let inks = [Ink::Title, Ink::Text, Ink::Dim, Ink::Hot, Ink::Error].map(|i| encode(rgb(i)));
    let back = BACK.map(encode);
    let rim = encode(RIM);
    let (width, height) = dots();
    let mut out = vec![0u8; pitch * (height * scale) as usize];
    for y in 0..height {
        let top = pitch * (y * scale) as usize;
        for x in 0..width {
            let colour = if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
                &rim
            } else {
                match lit(lines, x, y) {
                    Some(ink) => &inks[ink as usize],
                    None => &back[(y % 2) as usize],
                }
            };
            for i in 0..scale {
                let at = top + (x * scale + i) as usize * bytes;
                out[at..at + bytes].copy_from_slice(&colour[..bytes]);
            }
        }
        for i in 1..scale as usize {
            out.copy_within(top..top + pitch, top + i * pitch);
        }
    }
    out
}

/// The ink of the dot at `x`, `y`, if it is lit.
fn lit(lines: &[(Ink, String)], x: u32, y: u32) -> Option<Ink> {
    let (x, y) = (x.checked_sub(PAD)?, y.checked_sub(PAD)?);
    if x % CELL.0 >= GLYPH.0 || y % CELL.1 >= GLYPH.1 || x / CELL.0 >= COLUMNS {
        return None;
    }
    let (ink, line) = lines.get((y / CELL.1) as usize)?;
    let c = *line.as_bytes().get((x / CELL.0) as usize)?;
    let on = (glyph(c.to_ascii_uppercase())[(y % CELL.1) as usize] >> (GLYPH.0 - 1 - x % CELL.0))
        & 1
        != 0;
    on.then_some(*ink)
}

/// Counters read twice a second; most only grow.
#[derive(Clone, Copy, Default)]
struct Counters {
    drawn: u64,
    /// Goes back to 0 with the frame-rate line.
    dropped: u64,
    uploads: u64,
    upload_bytes: u64,
    full: u64,
    tile_calls: u64,
    tile_no_room: u64,
}

impl Counters {
    fn now() -> Counters {
        let get = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Relaxed);
        Counters {
            drawn: crate::draw::drawn(),
            dropped: crate::draw::dropped_now(),
            uploads: get(&crate::draw::HEAP_TEXTURES),
            upload_bytes: get(&crate::draw::HEAP_TEXTURE_BYTES),
            full: get(&crate::draw::HEAP_TEXTURES_FULL),
            tile_calls: get(&crate::tiles::STATS[6]),
            tile_no_room: get(&crate::tiles::STATS[9]),
        }
    }
}

/// What came since, of a counter that may go back to 0.
fn grew(was: u64, is: u64) -> u64 {
    if is >= was { is - was } else { is }
}

/// The numbers the text is made of: per frame, per second, and as they
/// are now.
#[derive(Clone, Debug, Default)]
struct Reading {
    uptime: Duration,
    fps: f64,
    generated_per_s: f64,
    frame_ms: f64,
    worst_ms: f64,
    draws: f64,
    dropped: f64,
    /// Video memory: budget, used; shared: used (bytes).
    vram: Option<[u64; 3]>,
    textures_mb: u64,
    targets_mb: u64,
    pool_mb: u64,
    card_buffers_mb: u64,
    staging_mb: u64,
    tiles_mb: u64,
    tile_heaps_mb: u64,
    tile_calls_per_s: f64,
    tile_no_room: u64,
    tile_no_room_new: u64,
    uploads_per_s: f64,
    upload_mb_per_s: f64,
    waiting: u64,
    full_new: u64,
    refused: (u64, u64),
    warnings: (u64, u64),
    latest: Vec<victory_core::logging::recent::Warning>,
    cost_us: f64,
}

fn age(of: Duration) -> String {
    let s = of.as_secs();
    match s {
        0..60 => format!("{s}S"),
        60..3600 => format!("{}M", s / 60),
        _ => format!("{}H", s / 3600),
    }
}

/// Only what the font draws; the rest a space.
fn printable(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_ascii_graphic() { c } else { ' ' })
        .collect()
}

fn fit(mut line: String) -> String {
    line.truncate(COLUMNS as usize);
    line
}

/// The console's lines.
fn text(r: &Reading, now: Instant) -> Vec<(Ink, String)> {
    let mb = |b: u64| b as f64 / f64::from(1 << 20);
    let gb = |b: u64| b as f64 / f64::from(1 << 30);
    let up = r.uptime.as_secs();
    let mut out = vec![(
        Ink::Title,
        format!(
            "VICTORY://CONSOLE  UP {:02}:{:02}:{:02}  F8 HIDE",
            up / 3600,
            up / 60 % 60,
            up % 60
        ),
    )];
    let mut line = |ink: Ink, text: String| out.push((ink, fit(text)));
    let slow = if r.fps < 20.0 { Ink::Hot } else { Ink::Text };
    line(
        slow,
        format!(
            "> FPS {:.1}  FRAME {:.1} MS  WORST {:.0} MS",
            r.fps, r.frame_ms, r.worst_ms
        ),
    );
    if r.generated_per_s > 0.0 {
        line(Ink::Dim, format!("> FRAMEGEN +{:.0}/S", r.generated_per_s));
    }
    let dropped = if r.dropped > 0.0 { Ink::Hot } else { Ink::Text };
    line(
        dropped,
        format!("> DRAWS {:.0}/F  DROPPED {:.0}/F", r.draws, r.dropped),
    );
    match r.vram {
        Some([budget, used, shared]) => {
            let pct = if budget > 0 {
                used as f64 * 100.0 / budget as f64
            } else {
                0.0
            };
            let ink = if pct >= 95.0 { Ink::Hot } else { Ink::Text };
            line(
                ink,
                format!(
                    "> VRAM {:.2}/{:.2} GB {pct:.0}%  SHARED {:.2} GB",
                    gb(used),
                    gb(budget),
                    gb(shared)
                ),
            );
        }
        None => line(Ink::Dim, "> VRAM --".to_owned()),
    }
    line(
        Ink::Text,
        format!(
            "> TEX {} MB  RT {} MB  CARD BUF {} MB",
            r.textures_mb, r.targets_mb, r.card_buffers_mb
        ),
    );
    line(
        Ink::Text,
        format!("> TEX POOL {} MB  STAGING {} MB", r.pool_mb, r.staging_mb),
    );
    let no_room = if r.tile_no_room_new > 0 {
        Ink::Hot
    } else {
        Ink::Text
    };
    line(
        no_room,
        format!(
            "> TILES {}/{} MB  MAPS {:.0}/S  NO ROOM {}",
            r.tiles_mb, r.tile_heaps_mb, r.tile_calls_per_s, r.tile_no_room
        ),
    );
    let full = if r.full_new > 0 { Ink::Hot } else { Ink::Text };
    line(
        full,
        format!(
            "> UPLOADS {:.0}/S {:.1} MB/S  QUEUE {}{}",
            r.uploads_per_s,
            r.upload_mb_per_s,
            r.waiting,
            if r.full_new > 0 { "  CARD FULL" } else { "" }
        ),
    );
    let refused = if r.refused.0 > 0 { Ink::Hot } else { Ink::Text };
    line(
        refused,
        format!(
            "> BUFFERS REFUSED {} ({:.0} MB)",
            r.refused.0,
            mb(r.refused.1)
        ),
    );
    let (warnings, errors) = r.warnings;
    let rule = format!("-- LOG  WARN {warnings}  ERR {errors} ");
    let pad = (COLUMNS as usize).saturating_sub(rule.len());
    line(
        if errors > 0 { Ink::Error } else { Ink::Dim },
        format!("{rule}{}", "-".repeat(pad)),
    );
    if r.latest.is_empty() {
        line(Ink::Dim, "  (NO WARNINGS)".to_owned());
    }
    for w in r.latest.iter().take(WARNINGS) {
        let times = if w.times > 1 {
            format!(" X{}", w.times)
        } else {
            String::new()
        };
        let head = format!("! {:>3} ", age(now.saturating_duration_since(w.last)));
        let room = (COLUMNS as usize).saturating_sub(head.len() + times.len());
        let body: String = printable(&w.text).chars().take(room).collect();
        line(
            if w.error { Ink::Error } else { Ink::Hot },
            format!("{head}{body}{times}"),
        );
    }
    line(
        Ink::Dim,
        format!("> THIS CONSOLE {:.0} US/FRAME  0 MB VRAM", r.cost_us),
    );
    out.truncate(LINES);
    out
}

/// The upload buffers of a box of that size and format.
struct Ring {
    format: DXGI_FORMAT,
    scale: u32,
    pitch: u32,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    turn: usize,
}

// SAFETY: free-threaded resources; the mapped memory is only written under
// the presenter's lock.
unsafe impl Send for Ring {}

impl Ring {
    fn new(host: &Host, format: DXGI_FORMAT, scale: u32) -> Option<Ring> {
        let (w, h) = dots();
        let pitch = (w * scale * bpp(format)? as u32).next_multiple_of(256);
        let bytes = u64::from(pitch) * u64::from(h * scale);
        let uploads = (0..UPLOADS)
            .map(|_| host.upload_buffer(bytes))
            .collect::<Option<Vec<_>>>()?;
        Some(Ring {
            format,
            scale,
            pitch,
            uploads,
            turn: 0,
        })
    }

    fn write(&mut self, lines: &[(Ink, String)]) {
        let picture = painted(lines, self.scale, self.format, self.pitch as usize);
        self.turn = (self.turn + 1) % UPLOADS;
        // SAFETY: a mapped upload buffer of the picture's size, which the
        // card last read more than a second ago.
        unsafe {
            std::ptr::copy_nonoverlapping(
                picture.as_ptr(),
                self.uploads[self.turn].1,
                picture.len(),
            )
        };
    }
}

/// The side console of a presenter.
pub(crate) struct Console {
    started: Instant,
    since: Instant,
    frames: u32,
    generated: u32,
    last: Instant,
    worst: f64,
    before: Counters,
    /// What it took since the last text.
    cost: Duration,
    lines: Vec<(Ink, String)>,
    changed: bool,
    ring: Option<Ring>,
    failed: bool,
}

impl Console {
    pub(crate) fn new() -> Console {
        let now = Instant::now();
        Console {
            started: now,
            since: now,
            frames: 0,
            generated: 0,
            last: now,
            worst: 0.0,
            before: Counters::default(),
            cost: Duration::ZERO,
            lines: Vec::new(),
            changed: false,
            ring: None,
            failed: false,
        }
    }

    /// Shown now.
    pub(crate) fn active(&self) -> bool {
        shown().load(Ordering::Relaxed) && !self.failed
    }

    /// A real frame was presented, with `generated` frames made between.
    pub(crate) fn tick(&mut self, host: &Host, generated: u32) {
        if pressed() {
            shown().fetch_xor(true, Ordering::Relaxed);
        }
        if !shown().load(Ordering::Relaxed) {
            self.frames = 0;
            return;
        }
        let now = Instant::now();
        if self.frames == 0 && now - self.last > 2 * EVERY {
            // (Shown from here on.)
            (self.since, self.last, self.worst, self.before) = (now, now, 0.0, Counters::now());
            self.generated = 0;
        }
        self.frames += 1;
        self.generated += generated;
        self.worst = self.worst.max((now - self.last).as_secs_f64() * 1e3);
        self.last = now;
        let elapsed = now - self.since;
        if elapsed < EVERY {
            return;
        }
        let frames = f64::from(self.frames);
        let secs = elapsed.as_secs_f64();
        let c = Counters::now();
        let b = self.before;
        let mem = host.video_memory();
        let reading = Reading {
            uptime: now - self.started,
            fps: frames / secs,
            generated_per_s: f64::from(self.generated) / secs,
            frame_ms: secs * 1e3 / frames,
            worst_ms: self.worst,
            draws: grew(b.drawn, c.drawn) as f64 / frames,
            dropped: grew(b.dropped, c.dropped) as f64 / frames,
            vram: mem.map(|[budget, used, _, shared]| [budget, used, shared]),
            textures_mb: crate::resource::filled_texture_bytes() >> 20,
            targets_mb: crate::resource::render_target_bytes() >> 20,
            pool_mb: crate::pool::texture_blocks_mib(),
            card_buffers_mb: crate::shadow::card_vram_bytes() >> 20,
            staging_mb: crate::texture::live_staging_bytes() >> 20,
            tiles_mb: crate::tiles::given_total() >> 20,
            tile_heaps_mb: crate::tiles::heaps_total() >> 20,
            tile_calls_per_s: grew(b.tile_calls, c.tile_calls) as f64 / secs,
            tile_no_room: c.tile_no_room,
            tile_no_room_new: grew(b.tile_no_room, c.tile_no_room),
            uploads_per_s: grew(b.uploads, c.uploads) as f64 / secs,
            upload_mb_per_s: grew(b.upload_bytes, c.upload_bytes) as f64
                / f64::from(1 << 20)
                / secs,
            waiting: crate::draw::HEAP_TEXTURES_WAITING.load(Ordering::Relaxed),
            full_new: grew(b.full, c.full),
            refused: crate::shadow::card_refused_stats(),
            warnings: victory_core::logging::recent::counts(),
            latest: victory_core::logging::recent::latest(),
            cost_us: self.cost.as_secs_f64() * 1e6 / frames,
        };
        self.lines = text(&reading, now);
        self.changed = true;
        (
            self.since,
            self.frames,
            self.generated,
            self.worst,
            self.before,
        ) = (now, 0, 0, 0.0, c);
        self.cost = now.elapsed();
    }

    /// Records the copy of the box onto `back` (a swap chain buffer of that
    /// size and format, in `D3D12_RESOURCE_STATE_COPY_DEST`); `keep` holds
    /// the upload buffer read until the list has run.
    pub(crate) fn draw(
        &mut self,
        host: &Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        keep: impl FnOnce(&ID3D12Resource),
    ) {
        if !self.active() || self.lines.is_empty() {
            return;
        }
        let began = Instant::now();
        let scale = scale(height);
        if self
            .ring
            .as_ref()
            .is_none_or(|r| (r.format, r.scale) != (format, scale))
        {
            self.ring = Ring::new(host, format, scale);
            self.failed = self.ring.is_none();
            self.changed = true;
        }
        let Some(ring) = self.ring.as_mut() else {
            return;
        };
        if std::mem::take(&mut self.changed) {
            ring.write(&self.lines);
        }
        let (w, h) = (dots().0 * scale, dots().1 * scale);
        let (cw, ch) = (w.min(width.saturating_sub(MARGIN)), h.min(height));
        if cw == 0 || ch == 0 {
            return;
        }
        let x = match asked().1 {
            Side::Right => width.saturating_sub(cw + MARGIN),
            Side::Left => MARGIN.min(width - cw),
        };
        // Below the title's own top corner HUD.
        let y = (height / 4).min(height - ch);
        let (source, _) = &ring.uploads[ring.turn];
        keep(source);
        // SAFETY: an open list, `back` in COPY_DEST, the upload buffer in
        // GENERIC_READ; the box lies within both.
        unsafe {
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(source),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: format,
                            Width: w,
                            Height: h,
                            Depth: 1,
                            RowPitch: ring.pitch,
                        },
                    },
                },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            let part = D3D12_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: cw,
                bottom: ch,
                back: 1,
            };
            list.CopyTextureRegion(&to, x, y, 0, &from, Some(&part));
        }
        self.cost += began.elapsed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading() -> Reading {
        Reading {
            uptime: Duration::from_secs(3725),
            fps: 29.94,
            frame_ms: 33.4,
            worst_ms: 41.0,
            draws: 1234.0,
            vram: Some([3050 << 20, 2900 << 20, 527 << 20]),
            textures_mb: 258,
            targets_mb: 233,
            pool_mb: 200,
            card_buffers_mb: 174,
            tiles_mb: 4,
            tile_heaps_mb: 16,
            tile_no_room: 3,
            tile_no_room_new: 1,
            uploads_per_s: 12.0,
            upload_mb_per_s: 3.4,
            warnings: (42, 0),
            latest: vec![victory_core::logging::recent::Warning {
                text: "device: a pipeline creation method that is not implemented: the title goes without".to_owned(),
                error: false,
                times: 29,
                last: Instant::now(),
            }],
            cost_us: 12.0,
            ..Reading::default()
        }
    }

    #[test]
    fn the_text_fits_and_flags_what_is_wrong() {
        let lines = text(&reading(), Instant::now());
        for (_, l) in &lines {
            assert!(l.len() <= COLUMNS as usize, "too long: {l:?}");
        }
        assert!(lines.len() <= LINES);
        assert_eq!(lines[0].1, "VICTORY://CONSOLE  UP 01:02:05  F8 HIDE");
        let find = |start: &str| {
            lines
                .iter()
                .find(|(_, l)| l.starts_with(start))
                .unwrap_or_else(|| panic!("{start}: {lines:#?}"))
        };
        // 2900 of 3050 MB: 95%, flagged.
        assert_eq!(find("> VRAM").0, Ink::Hot);
        assert_eq!(find("> VRAM").1, "> VRAM 2.83/2.98 GB 95%  SHARED 0.51 GB");
        assert_eq!(find("> FPS").0, Ink::Text);
        assert_eq!(find("> TILES").0, Ink::Hot, "a new level without memory");
        let warning = find("!");
        assert!(warning.1.ends_with(" X29"), "{warning:?}");
        assert!(
            warning.1.starts_with("!  0S DEVICE: ") || warning.1.starts_with("!  0S device: "),
            "{warning:?}"
        );
    }

    #[test]
    fn every_character_of_the_text_has_a_picture() {
        let lines = text(&reading(), Instant::now());
        for (_, l) in &lines {
            for c in l.bytes().filter(|c| *c != b' ') {
                assert!(
                    glyph(c.to_ascii_uppercase()).iter().any(|r| *r != 0),
                    "no picture for {:?} in {l:?}",
                    c as char
                );
            }
        }
    }

    #[test]
    fn a_box_is_painted() {
        let lines = vec![(Ink::Text, "I".to_owned()), (Ink::Hot, " I".to_owned())];
        for scale in [1, 2] {
            let format = DXGI_FORMAT_R8G8B8A8_UNORM;
            let (w, h) = dots();
            let pitch = (w * scale * 4).next_multiple_of(256) as usize;
            let picture = painted(&lines, scale, format, pitch);
            assert_eq!(picture.len(), pitch * (h * scale) as usize);
            let at = |x: u32, y: u32| {
                &picture[(y * scale) as usize * pitch + (x * scale) as usize * 4..][..4]
            };
            let px = |c: [u8; 3]| [c[0], c[1], c[2], 255];
            assert_eq!(at(0, 0), px(RIM));
            // "I"'s top row is lit in its middle; the second line's "I" is
            // a cell on, in the other ink.
            assert_eq!(at(PAD + 2, PAD), px(rgb(Ink::Text)));
            assert_eq!(at(PAD + CELL.0 + 2, PAD + CELL.1), px(rgb(Ink::Hot)));
            assert_eq!(at(PAD, PAD + 1), px(BACK[((PAD + 1) % 2) as usize]));
        }
    }

    #[test]
    fn the_switch() {
        assert_eq!(parse(None), (false, Side::Right));
        assert_eq!(parse(Some("1")), (true, Side::Right));
        assert_eq!(parse(Some("left")), (true, Side::Left));
        assert_eq!(parse(Some("0")), (false, Side::Right));
    }
}
