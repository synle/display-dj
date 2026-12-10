use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};

static PREFERENCES_WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Absolute floor for brightness — never allow less than this regardless of user config.
pub const ABSOLUTE_MIN_BRIGHTNESS: u32 = 5;

/// Absolute ceiling for the *minimum* brightness preference.
///
/// Brightness is applied as `value.clamp(effective_min_brightness(), 100)`, and
/// `u32::clamp` **panics** when `min > max`. Without this ceiling a hand-edited
/// `"minBrightness": 150` in preferences.json panics every brightness code path
/// (slider, tray, keybinding, night-mode timer). See [`Preferences::sanitize`].
pub const ABSOLUTE_MAX_MIN_BRIGHTNESS: u32 = 100;

/// Key suffixes and commands shared by macOS and non-macOS tiling defaults.
/// Keep this as one table so both platform sets stay paired.
const DEFAULT_TILING_BINDINGS: [(&str, &str); 11] = [
    ("Left", "command/tile/leftThird"),
    ("C", "command/tile/centerThird"),
    ("M", "command/tile/centerThird"),
    ("Right", "command/tile/rightThird"),
    ("Up", "command/tile/leftTwoThirds"),
    ("Down", "command/tile/rightTwoThirds"),
    (",", "command/tile/leftHalf"),
    (".", "command/tile/rightHalf"),
    ("/", "command/tile/maximize"),
    ("A", "command/tile/exposeApp"),
    ("E", "command/tile/expose"),
];

/// Build paired tiling defaults using only the platform-specific modifier prefix.
fn default_tiling_keybindings() -> Vec<KeyBinding> {
    let prefix = if cfg!(target_os = "macos") {
        "Super+Ctrl"
    } else {
        "Ctrl+Alt"
    };

    DEFAULT_TILING_BINDINGS
        .iter()
        .map(|(key, command)| KeyBinding {
            key: format!("{prefix}+{key}"),
            command: CommandValue::Single((*command).into()),
        })
        .collect()
}

/// Build z-order defaults with Cmd on macOS and Alt on Windows/Linux.
fn default_zorder_keybindings_for_platform(is_macos: bool) -> [KeyBinding; 2] {
    let modifier = if is_macos { "Super" } else { "Alt" };
    [
        KeyBinding {
            key: format!("Shift+Ctrl+{modifier}+Left"),
            command: CommandValue::Single("command/app/moveToBack".into()),
        },
        KeyBinding {
            key: format!("Shift+Ctrl+{modifier}+Right"),
            command: CommandValue::Single("command/app/moveToFront".into()),
        },
    ]
}

/// Build platform-specific shell-action shortcuts.
fn default_system_keybindings_for_platform(
    is_macos: bool,
    is_windows: bool,
    is_linux: bool,
) -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    if is_macos || is_windows {
        let prefix = if is_macos {
            "Ctrl+Super+Shift"
        } else {
            "Ctrl+Alt+Shift"
        };
        bindings.extend([
            KeyBinding {
                key: format!("{prefix}+Up"),
                command: CommandValue::Single("command/system/taskView".into()),
            },
            KeyBinding {
                key: format!("{prefix}+Down"),
                command: CommandValue::Single("command/system/showDesktop".into()),
            },
        ]);
    }
    if is_windows || is_linux {
        bindings.push(KeyBinding {
            key: "Ctrl+Alt+Q".into(),
            command: CommandValue::Single("command/system/lockScreen".into()),
        });
    }
    bindings
}

/// Default-value helper for `bool` fields that should default to `true` when
/// missing from a deserialized config. `#[serde(default)]` alone yields `false`
/// for bools, which would silently disable newly-added snap-zone toggles on
/// older configs after an upgrade.
fn default_true() -> bool {
    true
}

/// Return the Tile Snap default for one platform.
///
/// Windows keeps this opt-in because its native Snap UI competes for the same
/// drag edges. Other platforms preserve the existing enabled-by-default
/// behavior.
const fn default_tile_snap_enabled_for_platform(is_windows: bool) -> bool {
    !is_windows
}

/// Tiling window manager preferences.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct TilingPreferences {
    /// Master toggle to enable/disable all tiling features.
    pub enabled: bool,
    /// Percentage for half splits (affects halves and quarter corners).
    pub half_ratio: u32,
    /// Percentage for third splits. Center/middle = 100 - 2*third.
    pub third_ratio: u32,
    /// Gap in points between tiled windows and screen edges.
    pub gap: u32,
    /// Toggle to enable/disable Tile Snap (mouse edge snapping). Only effective
    /// when `enabled` is also true. Defaults to false on Windows and true
    /// elsewhere.
    pub tile_snap_enabled: bool,
    /// Tile Snap: pixel width of the side edge hot zone (left/right/bottom).
    pub side_edge_trigger: u32,
    /// Tile Snap: pixel height of the top edge hot zone (maximize trigger).
    pub top_edge_trigger: u32,
    /// Tile Snap: pixel size of the corner hot zone (quarter tile trigger).
    pub corner_trigger: u32,
    /// Tile Snap zone visibility: top edge (maximize). Default true.
    /// When false, the top-edge strip is neither drawn nor hit-tested.
    #[serde(default = "default_true")]
    pub snap_top_edge_enabled: bool,
    /// Tile Snap zone visibility: left edge (left-half snap). Default true.
    #[serde(default = "default_true")]
    pub snap_left_edge_enabled: bool,
    /// Tile Snap zone visibility: right edge (right-half snap). Default true.
    #[serde(default = "default_true")]
    pub snap_right_edge_enabled: bool,
    /// Tile Snap zone visibility: top-left corner (top-left quarter). Default true.
    #[serde(default = "default_true")]
    pub snap_top_left_corner_enabled: bool,
    /// Tile Snap zone visibility: top-right corner (top-right quarter). Default true.
    #[serde(default = "default_true")]
    pub snap_top_right_corner_enabled: bool,
    /// Tile Snap zone visibility: bottom-left corner (bottom-left quarter). Default true.
    #[serde(default = "default_true")]
    pub snap_bottom_left_corner_enabled: bool,
    /// Tile Snap zone visibility: bottom-right corner (bottom-right quarter). Default true.
    #[serde(default = "default_true")]
    pub snap_bottom_right_corner_enabled: bool,
    /// Tile Snap zone visibility: bottom row 1/3 markers (left/center/right thirds).
    /// Default true. Toggles all three 1/3 markers as a group.
    #[serde(default = "default_true")]
    pub snap_bottom_thirds_enabled: bool,
    /// Tile Snap zone visibility: bottom row 2/3 markers (left-2/3 and right-2/3).
    /// Default true. The 2/3 markers are rendered twice as wide as the 1/3 markers
    /// (`corner_trigger * 2` vs `corner_trigger`) so the visual size matches the
    /// 2× layout ratio they apply.
    #[serde(default = "default_true")]
    pub snap_bottom_two_thirds_enabled: bool,
    /// Master toggle to enable/disable Exposé features.
    pub expose_enabled: bool,
    /// Exposé: number of columns in the grid.
    pub expose_columns: u32,
    /// Exposé: number of rows in the grid.
    pub expose_rows: u32,
    /// Exposé layout strategy: "spread" distributes windows evenly across all
    /// displays; "fill" packs each display to capacity before using the next.
    pub expose_layout_strategy: String,
    /// Exposé: minimum grid cell width in logical pixels. Cells smaller than
    /// this cause windows to overflow to less-crowded displays. Scaled by
    /// display DPI on Windows (macOS uses points natively).
    pub expose_min_width: u32,
    /// Exposé: minimum grid cell height in logical pixels. Same scaling as width.
    pub expose_min_height: u32,
    /// Legacy field for backward-compatible deserialization of old configs.
    /// Not serialized; on load, if columns/rows are at defaults and this is
    /// non-zero, we migrate sqrt(value) into columns and rows.
    #[serde(default, skip_serializing)]
    pub expose_max_windows: u32,
}

impl TilingPreferences {
    /// Clamp the tiling numerics that feed the layout math.
    ///
    /// `calculate_target_rect` derives tile geometry from these directly:
    /// - `third_ratio > 50` makes the center/middle third `dw * (1 - 2t)`
    ///   **negative**, so "center third" tiles collapse to a 1px sliver (Linux)
    ///   or get a garbage size (macOS / Windows).
    /// - `half_ratio` at 0 or 100 yields a zero-width tile.
    /// - an oversized `gap` makes the whole usable area `display - 2*gap`
    ///   negative, which breaks every layout and Exposé cell.
    /// - `expose_columns` / `expose_rows` of 0 would divide by zero in the
    ///   Exposé grid math.
    ///
    /// None of these have both-sided bounds anywhere else, and only some have a
    /// UI control at all, so this is the single choke point.
    pub fn sanitize(&mut self) {
        // Thirds must stay strictly under 50% or the center third goes negative.
        self.third_ratio = self.third_ratio.clamp(10, 45);
        // Halves must leave a non-empty tile on both sides.
        self.half_ratio = self.half_ratio.clamp(10, 90);
        // A gap beyond this can't fit on any real display; the per-display
        // guard in `calculate_target_rect` handles the small-display case.
        self.gap = self.gap.min(200);
        // A 0-column or 0-row grid divides by zero in the Exposé layout.
        self.expose_columns = self.expose_columns.clamp(1, 20);
        self.expose_rows = self.expose_rows.clamp(1, 20);
        self.expose_min_width = self.expose_min_width.clamp(50, 10_000);
        self.expose_min_height = self.expose_min_height.clamp(50, 10_000);
        self.side_edge_trigger = self.side_edge_trigger.clamp(1, 500);
        self.top_edge_trigger = self.top_edge_trigger.clamp(1, 500);
        self.corner_trigger = self.corner_trigger.clamp(1, 500);
    }
}

impl Default for TilingPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            half_ratio: 50,
            third_ratio: 33,
            gap: 0,
            tile_snap_enabled: default_tile_snap_enabled_for_platform(cfg!(target_os = "windows")),
            side_edge_trigger: 18,
            top_edge_trigger: 18,
            corner_trigger: 30,
            snap_top_edge_enabled: true,
            snap_left_edge_enabled: true,
            snap_right_edge_enabled: true,
            snap_top_left_corner_enabled: true,
            snap_top_right_corner_enabled: true,
            snap_bottom_left_corner_enabled: true,
            snap_bottom_right_corner_enabled: true,
            snap_bottom_thirds_enabled: true,
            snap_bottom_two_thirds_enabled: true,
            expose_enabled: true,
            expose_columns: 2,
            expose_rows: 3,
            expose_layout_strategy: "fill".into(),
            expose_min_width: 400,
            expose_min_height: 300,
            expose_max_windows: 0,
        }
    }
}

/// Returns the default `brightness_mode` value for `MonitorMetadata`.
///
/// Used by `#[serde(default = "...")]` so old `preferences.json` files (written
/// before the `brightnessMode` field existed) deserialize without error and end
/// up with the auto-discovery path enabled.
pub fn default_brightness_mode() -> String {
    "auto".into()
}

/// Per-monitor metadata stored in preferences. Acts as a persistent registry —
/// entries are added when a monitor is first detected and never removed on unplug,
/// so labels and sort order survive across plug/unplug cycles.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MonitorMetadata {
    /// Composite unique key: "{api_id}::{api_name}" (e.g. "1::Dell U2723QE")
    pub uid: String,
    /// Raw ID from the platform display API (`core::DisplayInfo`, e.g. "1", "builtin")
    pub api_id: String,
    /// Model name from the platform display API (`core::DisplayInfo`, e.g. "Dell U2723QE")
    pub api_name: String,
    /// User-set friendly label. Empty string means use api_name.
    pub label: String,
    /// Sort order for UI display. Lower values come first.
    pub sort_order: i32,
    /// Whether the monitor is hidden from the default UI view.
    #[serde(default)]
    pub hidden: bool,
    /// Brightness control strategy for this monitor. One of:
    /// - `"auto"` (default) — try DDC, then gamma, then fall back to the
    ///   soft-overlay window when both hardware paths fail.
    /// - `"ddc"` — DDC/CI only, no overlay (use for panels that work fine over
    ///   I2C; useful to disable the overlay fallback if you have a flicker).
    /// - `"gamma"` — GDI `SetDeviceGammaRamp` only, no overlay.
    /// - `"overlay"` — skip the hardware paths entirely and dim with the
    ///   transparent overlay window. The only mode that works on USB-C
    ///   Samsung Smart Monitors on Intel Iris Xe (no DDC response, gamma
    ///   silently rejected by the driver).
    ///
    /// Defaults to `"auto"` so existing configs and new monitors keep working
    /// without user intervention.
    #[serde(default = "default_brightness_mode")]
    pub brightness_mode: String,
}

/// Default profile applied by the night-mode schedule at night and by Shift+F1.
pub const DEFAULT_NIGHT_PROFILE: &str = "Focus";
/// Default profile applied by the night-mode schedule at day and by Shift+F2.
pub const DEFAULT_DAY_PROFILE: &str = "Daylight";

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct NightModeSchedule {
    pub enabled: bool,
    /// "HH:MM" 24-hour format
    pub night_start: String,
    pub night_brightness: u32,
    /// "HH:MM" 24-hour format
    pub day_start: String,
    pub day_brightness: u32,
    /// Optional commands to execute when night mode activates.
    /// When non-empty, these replace the default brightness + dark mode behavior.
    /// Each string is a command (e.g. "command/changeBrightness/20", "command/changeDarkMode/dark").
    pub night_commands: Vec<String>,
    /// Optional commands to execute when day mode activates.
    /// When non-empty, these replace the default brightness + light mode behavior.
    pub day_commands: Vec<String>,
    /// Profile name applied when night mode activates (default "Focus").
    /// Takes precedence over the legacy brightness fallback when it resolves.
    pub night_profile: String,
    /// Profile name applied when day mode activates (default "Daylight").
    pub day_profile: String,
}

impl Default for NightModeSchedule {
    fn default() -> Self {
        Self {
            enabled: false,
            night_start: "21:00".into(),
            night_brightness: 20,
            day_start: "07:00".into(),
            day_brightness: 100,
            night_commands: Vec::new(),
            day_commands: Vec::new(),
            night_profile: DEFAULT_NIGHT_PROFILE.into(),
            day_profile: DEFAULT_DAY_PROFILE.into(),
        }
    }
}

/// A single rule within a layout preset: match windows by app name and apply a tiling layout.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct LayoutRule {
    /// Substring to match against the window's owner/app name (case-insensitive).
    pub app_match: String,
    /// TilingLayout name as a camelCase string (e.g. "leftHalf", "maximize").
    pub layout: String,
    /// Optional 0-based display index. If None, tiles on the window's current display.
    pub display_index: Option<usize>,
}

/// Tracks the wallpaper path set on a specific monitor.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MonitorWallpaper {
    /// UID of the monitor (e.g. "1::Dell U2723QE").
    pub monitor_uid: String,
    /// Path to the wallpaper file in the wallpapers directory.
    pub wallpaper_path: String,
}

/// Wallpaper preferences: fit mode, current wallpaper state, and slideshow config.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct WallpaperPreferences {
    /// How the wallpaper image fits the screen: fill, fit, stretch, center, tile.
    pub fit: String,
    /// Path to the currently active wallpaper in our wallpapers directory (all-monitors).
    pub current_wallpaper_path: Option<String>,
    /// Per-monitor wallpaper state.
    pub per_monitor_wallpapers: Vec<MonitorWallpaper>,
    /// Whether slideshow is enabled (persisted so it resumes on app restart).
    pub slideshow_enabled: bool,
    /// Folder path for slideshow images.
    pub slideshow_folder: Option<String>,
    /// Slideshow interval, minutes component (combined with seconds; total minimum 5s).
    pub slideshow_interval_minutes: u32,
    /// Slideshow interval, extra seconds component (0-59).
    pub slideshow_interval_seconds: u32,
    /// Slideshow cycling order: "forward", "backward", "random".
    pub slideshow_order: String,
    /// Path of the last image the slideshow displayed; used to resume on startup.
    pub slideshow_last_path: Option<String>,
}

impl Default for WallpaperPreferences {
    fn default() -> Self {
        Self {
            fit: "fill".into(),
            current_wallpaper_path: None,
            per_monitor_wallpapers: Vec::new(),
            slideshow_enabled: false,
            slideshow_folder: None,
            slideshow_interval_minutes: 30,
            slideshow_interval_seconds: 0,
            slideshow_order: "forward".into(),
            slideshow_last_path: None,
        }
    }
}

impl WallpaperPreferences {
    /// Total slideshow interval in seconds (minutes * 60 + seconds), floored at
    /// [`crate::core::wallpaper::MIN_SLIDESHOW_INTERVAL_SECS`].
    ///
    /// Returns: `u64` seconds.
    pub fn slideshow_interval_total_secs(&self) -> u64 {
        (self.slideshow_interval_minutes as u64 * 60 + self.slideshow_interval_seconds as u64)
            .max(crate::core::wallpaper::MIN_SLIDESHOW_INTERVAL_SECS)
    }
}

/// A named window layout preset containing one or more layout rules.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
#[derive(Default)]
pub struct LayoutPreset {
    /// User-visible name for this preset.
    pub name: String,
    /// Ordered list of rules. Each matched window is tiled once (first matching rule wins).
    pub rules: Vec<LayoutRule>,
}

/// User-defined settings for a stable platform audio-output device identifier.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AudioOutputMetadata {
    /// Stable platform identifier for the audio output.
    pub id: String,
    /// Optional user-defined label. Empty labels persist only with a non-default state.
    pub label: String,
    /// Display DJ availability state. Older preferences default to enabled.
    #[serde(default)]
    pub state: crate::core::audio_output::AudioOutputDeviceState,
    /// Optional user-defined position in the speaker list.
    #[serde(default)]
    pub sort_order: Option<usize>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub show_individual_displays: bool,
    pub min_brightness: u32,
    pub key_bindings: Vec<KeyBinding>,
    /// Backend-owned marker for the one-time Windows/Linux lock shortcut migration.
    pub lock_screen_binding_initialized: bool,
    pub profiles: Vec<Profile>,
    pub night_mode_schedule: NightModeSchedule,
    pub show_contrast: bool,
    /// Beta: show the per-display DPI scaling section in Settings. Defaults off.
    pub show_dpi_settings: bool,
    /// Lowest DPI scale percent offered; clamped to `[DPI_ABSOLUTE_MIN, DPI_ABSOLUTE_MAX]`.
    pub dpi_min_percent: u32,
    /// Highest DPI scale percent offered; clamped and kept `>= dpi_min_percent`.
    pub dpi_max_percent: u32,
    /// Step interval (percent) for continuous-scale backends (Linux/xrandr);
    /// clamped to `[DPI_STEP_MIN, DPI_STEP_MAX]`.
    pub dpi_step_percent: u32,
    pub debug_logging: bool,
    pub launch_at_login: bool,
    /// Windows only: best-effort re-enable Loudness Equalization on the active
    /// speaker at startup and each popup open. Defaults on.
    pub loudness_equalization_preferred: bool,
    /// Linux only: last screen-lock command that exited successfully.
    pub linux_lock_command: Option<String>,
    pub monitor_configs: Vec<MonitorMetadata>,
    /// User-defined labels for audio output devices, keyed by stable platform ID.
    pub audio_output_configs: Vec<AudioOutputMetadata>,
    pub tiling: TilingPreferences,
    /// Named window layout presets. Each preset contains rules that match windows
    /// by app name and apply tiling layouts. Triggered via `command/layout/{name_or_index}`.
    pub layout_presets: Vec<LayoutPreset>,
    /// Wallpaper preferences: fit mode and current wallpaper path.
    pub wallpaper: WallpaperPreferences,
    /// Last slider values changed from within Display DJ. Backend-owned:
    /// `save_preferences` keeps the in-memory copy instead of the payload's.
    pub last_known_values: LastKnownValues,
}

/// Last-known slider values set from Display DJ, rendered instead of live
/// hardware reads and re-applied once at startup.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LastKnownValues {
    /// Aggregate "All Monitors" brightness slider.
    pub all_brightness: Option<u32>,
    /// Per-monitor brightness keyed by monitor `uid`.
    pub monitor_brightness: std::collections::BTreeMap<String, u32>,
    /// Aggregate "All Monitors" contrast slider.
    pub all_contrast: Option<u32>,
    /// Per-monitor contrast keyed by monitor `uid`.
    pub monitor_contrast: std::collections::BTreeMap<String, u32>,
    /// Aggregate "All Speakers" volume slider.
    pub all_volume: Option<u32>,
    /// Per-speaker volume keyed by stable audio-output device ID.
    pub speaker_volume: std::collections::BTreeMap<String, u32>,
    /// Last speaker selected from Display DJ.
    pub selected_speaker_id: Option<String>,
}

/// Partial update merged into [`LastKnownValues`] by `record_last_known_values`.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct LastKnownValuesPatch {
    pub all_brightness: Option<u32>,
    pub monitor_brightness: std::collections::BTreeMap<String, u32>,
    pub all_contrast: Option<u32>,
    pub monitor_contrast: std::collections::BTreeMap<String, u32>,
    pub all_volume: Option<u32>,
    pub speaker_volume: std::collections::BTreeMap<String, u32>,
    pub selected_speaker_id: Option<String>,
}

impl LastKnownValues {
    /// Merges a patch, clamping every value to `[0, 100]`.
    ///
    /// # Arguments
    /// * `patch` - Fields to overwrite; absent fields keep their stored value.
    pub fn merge(&mut self, patch: LastKnownValuesPatch) {
        if let Some(v) = patch.all_brightness {
            self.all_brightness = Some(v.min(100));
        }
        for (k, v) in patch.monitor_brightness {
            self.monitor_brightness.insert(k, v.min(100));
        }
        if let Some(v) = patch.all_contrast {
            self.all_contrast = Some(v.min(100));
        }
        for (k, v) in patch.monitor_contrast {
            self.monitor_contrast.insert(k, v.min(100));
        }
        if let Some(v) = patch.all_volume {
            self.all_volume = Some(v.min(100));
        }
        for (k, v) in patch.speaker_volume {
            self.speaker_volume.insert(k, v.min(100));
        }
        if let Some(id) = patch.selected_speaker_id {
            self.selected_speaker_id = Some(id);
        }
    }

    /// Clamps hand-edited values to `[0, 100]`.
    pub fn sanitize(&mut self) {
        self.all_brightness = self.all_brightness.map(|v| v.min(100));
        self.all_volume = self.all_volume.map(|v| v.min(100));
        self.all_contrast = self.all_contrast.map(|v| v.min(100));
        self.monitor_contrast
            .values_mut()
            .for_each(|v| *v = (*v).min(100));
        self.monitor_brightness
            .values_mut()
            .for_each(|v| *v = (*v).min(100));
        self.speaker_volume
            .values_mut()
            .for_each(|v| *v = (*v).min(100));
    }
}

/// Merges last-known slider values into preferences and persists them.
///
/// Async to avoid the macOS tray run-loop starvation pitfall.
#[tauri::command]
pub async fn record_last_known_values(
    state: tauri::State<'_, crate::AppState>,
    patch: LastKnownValuesPatch,
) -> Result<(), String> {
    let mut prefs = state.preferences.lock().map_err(|e| e.to_string())?;
    prefs.last_known_values.merge(patch);
    save_preferences_to_disk(&prefs)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KeyBinding {
    pub key: String,
    pub command: CommandValue,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Profile {
    pub name: String,
    pub command: CommandValue,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            command: CommandValue::Single(String::new()),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(untagged)]
pub enum CommandValue {
    Single(String),
    Multiple(Vec<String>),
}

impl Preferences {
    /// Returns the effective minimum brightness, bounded on **both** sides.
    ///
    /// The upper bound is load-bearing: callers do
    /// `value.clamp(effective_min_brightness(), 100)`, and `u32::clamp` panics
    /// when `min > max`. Clamping here means a corrupt or hand-edited
    /// `minBrightness` can never panic a brightness path.
    pub fn effective_min_brightness(&self) -> u32 {
        self.min_brightness
            .clamp(ABSOLUTE_MIN_BRIGHTNESS, ABSOLUTE_MAX_MIN_BRIGHTNESS)
    }

    /// Clamp every user-editable numeric into a range the rest of the app can
    /// safely consume.
    ///
    /// `preferences.json` is a documented hand-editing surface (the tray exposes
    /// "Open App Preferences", and layout presets can only be configured that
    /// way), so every numeric here is untrusted input. The UI clamps these on
    /// its own sliders, but the backend consumes the raw file directly on
    /// startup and from the tray / keybinding / night-mode paths, which never
    /// pass through the UI.
    ///
    /// Called from [`load_preferences`] (disk -> memory) and from the
    /// `save_preferences` command (frontend -> memory + disk) so both entry
    /// points are covered.
    pub fn sanitize(&mut self) {
        self.min_brightness = self
            .min_brightness
            .clamp(ABSOLUTE_MIN_BRIGHTNESS, ABSOLUTE_MAX_MIN_BRIGHTNESS);
        (self.dpi_min_percent, self.dpi_max_percent) =
            crate::core::dpi::clamp_dpi_range(self.dpi_min_percent, self.dpi_max_percent);
        self.dpi_step_percent = crate::core::dpi::clamp_dpi_step(self.dpi_step_percent);
        self.tiling.sanitize();
        self.last_known_values.sanitize();
        self.night_mode_schedule.night_brightness = self
            .night_mode_schedule
            .night_brightness
            .clamp(ABSOLUTE_MIN_BRIGHTNESS, 100);
        self.night_mode_schedule.day_brightness = self
            .night_mode_schedule
            .day_brightness
            .clamp(ABSOLUTE_MIN_BRIGHTNESS, 100);
        // 24h cap matches the Settings hours dropdown.
        self.wallpaper.slideshow_interval_minutes =
            self.wallpaper.slideshow_interval_minutes.clamp(0, 24 * 60);
        self.wallpaper.slideshow_interval_seconds =
            self.wallpaper.slideshow_interval_seconds.clamp(0, 59);
    }
}

impl Default for Preferences {
    fn default() -> Self {
        let mut key_bindings = vec![
            KeyBinding {
                key: "Shift+Escape".into(),
                command: CommandValue::Single("command/changeDarkMode/toggle".into()),
            },
            KeyBinding {
                key: "Shift+F1".into(),
                command: CommandValue::Single(format!(
                    "command/changeProfile/{DEFAULT_NIGHT_PROFILE}"
                )),
            },
            KeyBinding {
                key: "Shift+F2".into(),
                command: CommandValue::Single(format!(
                    "command/changeProfile/{DEFAULT_DAY_PROFILE}"
                )),
            },
            KeyBinding {
                key: "Shift+F3".into(),
                command: CommandValue::Single("command/changeBrightness/0".into()),
            },
            KeyBinding {
                key: "Shift+F4".into(),
                command: CommandValue::Single("command/changeBrightness/50".into()),
            },
            KeyBinding {
                key: "Shift+F5".into(),
                command: CommandValue::Single("command/changeBrightness/100".into()),
            },
            KeyBinding {
                key: "Shift+F10".into(),
                command: CommandValue::Single("command/changeVolume/0".into()),
            },
            KeyBinding {
                key: "Shift+F11".into(),
                command: CommandValue::Single("command/changeVolume/10".into()),
            },
            KeyBinding {
                key: "Shift+F12".into(),
                command: CommandValue::Single("command/changeVolume/100".into()),
            },
        ];
        key_bindings.extend(default_tiling_keybindings());
        key_bindings.extend(default_system_keybindings_for_platform(
            cfg!(target_os = "macos"),
            cfg!(target_os = "windows"),
            cfg!(target_os = "linux"),
        ));
        key_bindings.extend(default_zorder_keybindings_for_platform(cfg!(
            target_os = "macos"
        )));

        Self {
            show_individual_displays: false,
            min_brightness: 10,
            key_bindings,
            lock_screen_binding_initialized: true,
            profiles: vec![
                Profile {
                    name: "Presentation".into(),
                    command: CommandValue::Multiple(vec![
                        "command/changeBrightness/100".into(),
                        "command/changeDarkMode/light".into(),
                        "command/changeVolume/50".into(),
                    ]),
                },
                Profile {
                    name: DEFAULT_NIGHT_PROFILE.into(),
                    command: CommandValue::Multiple(vec![
                        "command/changeBrightness/75".into(),
                        "command/changeDarkMode/dark".into(),
                        "command/changeVolume/50".into(),
                    ]),
                },
                Profile {
                    name: DEFAULT_DAY_PROFILE.into(),
                    command: CommandValue::Multiple(vec![
                        "command/changeBrightness/100".into(),
                        "command/changeDarkMode/light".into(),
                        "command/changeVolume/100".into(),
                    ]),
                },
            ],
            night_mode_schedule: NightModeSchedule::default(),
            show_contrast: false,
            show_dpi_settings: false,
            dpi_min_percent: crate::core::dpi::DPI_DEFAULT_MIN,
            dpi_max_percent: crate::core::dpi::DPI_DEFAULT_MAX,
            dpi_step_percent: crate::core::dpi::DPI_DEFAULT_STEP,
            debug_logging: false,
            launch_at_login: false,
            loudness_equalization_preferred: true,
            linux_lock_command: None,
            monitor_configs: Vec::new(),
            audio_output_configs: Vec::new(),
            tiling: TilingPreferences::default(),
            layout_presets: Vec::new(),
            wallpaper: WallpaperPreferences::default(),
            last_known_values: LastKnownValues::default(),
        }
    }
}

/// Rotate a text log once it passes this many lines.
pub(crate) const MAX_LOG_LINES: usize = 80_000;

/// Drop this many oldest lines on rotation, keeping the newest 70,000.
pub(crate) const LOG_LINES_TO_TRIM: usize = 10_000;

/// Returns the path to the debug log file in the app's config directory.
/// Dev builds use `debug-dev.log`, production builds use `debug.log`
/// so local testing and installed app logs don't intermix.
pub fn debug_log_path() -> PathBuf {
    let filename = if env!("IS_DEV_BUILD") == "true" {
        "debug-dev.log"
    } else {
        "debug.log"
    };
    config_dir().join(filename)
}

/// First line of a rotated log: a whole debug-log line or a crash-log entry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogBoundary {
    Line,
    Entry,
}

/// Drop every non-ASCII character from text before it reaches a log file.
///
/// UTF-8 itself is safe; the earlier crash came from slicing a `String` at a
/// byte inside a multibyte character. Keeping log files pure ASCII removes
/// that whole class of bug, even for legacy files written by older builds.
pub(crate) fn ascii_log_text(text: &str) -> String {
    text.chars()
        .filter(|character| character.is_ascii())
        .collect()
}

/// Newest slice of `content` after line-based rotation, or `None` when the log
/// is still under [`MAX_LOG_LINES`].
///
/// Counting newlines and slicing at line starts keeps every cut on a UTF-8
/// character boundary. Crash logs advance to the next `==========` marker so a
/// rotation never produces a half-written panic record.
fn rotated_log_content(content: &str, boundary: LogBoundary) -> Option<&str> {
    let line_count = content.bytes().filter(|&byte| byte == b'\n').count();
    if line_count <= MAX_LOG_LINES {
        return None;
    }

    let drop_index = LOG_LINES_TO_TRIM - 1;
    let start = content
        .match_indices('\n')
        .enumerate()
        .filter(|(index, _)| *index >= drop_index)
        .map(|(_, (newline, _))| newline + 1)
        .find(|offset| {
            boundary == LogBoundary::Line || content[*offset..].starts_with("==========")
        })?;
    Some(&content[start..])
}

/// Rotate `path` in place when it exceeds [`MAX_LOG_LINES`], dropping the
/// oldest [`LOG_LINES_TO_TRIM`] lines. Read and write failures are ignored so
/// logging never panics or blocks startup.
pub(crate) fn rotate_log_if_needed(path: &Path, boundary: LogBoundary) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    // Every line needs at least one byte, so a smaller file cannot hold 80k lines.
    if meta.len() <= MAX_LOG_LINES as u64 {
        return;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return;
    };
    let Some(rotated) = rotated_log_content(&content, boundary) else {
        return;
    };
    let _ = std::fs::write(path, rotated);
}

/// Global "is debug logging on" flag for context-free callers (the `log::Log`
/// fanout in `lib.rs`, modules under `core/*`, etc. — anywhere we can't reach
/// `AppState`). `lib.rs::run()` sets this from `preferences.debug_logging`
/// after loading prefs, and `save_preferences` re-syncs it on every save.
///
/// We keep `write_debug_log(state, …)` as the canonical entry point for code
/// that already holds an `AppState`, and `write_debug_log_unbound(…)` for
/// everything else. Both honor this flag and append to the same file, so the
/// resulting log is interleaved in chronological order regardless of which
/// helper produced each line.
pub static DEBUG_LOG_ENABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Append a line to the debug log without an `AppState`. Honors
/// `DEBUG_LOG_ENABLED`; no-op when disabled. Used by the `log::Log` tee
/// installed in `lib.rs::run()` and by direct callers in `core::*` that
/// can't take `AppState` because they live below the Tauri layer.
pub fn write_debug_log_unbound(message: &str) {
    if !DEBUG_LOG_ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    write_debug_log_forced(message);
}

/// Append a line to the debug log regardless of `DEBUG_LOG_ENABLED`.
///
/// Used for `ERROR`-level records so real failures are always persisted even
/// when the user has not turned on debug logging. Rotates the file at 80,000
/// lines by dropping the oldest 10,000 lines. New entries are ASCII-only.
pub fn write_debug_log_forced(message: &str) {
    let path = debug_log_path();
    rotate_log_if_needed(&path, LogBoundary::Line);
    let timestamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let line = ascii_log_text(&format!("[{}] {}\n", timestamp, message));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = file.write_all(line.as_bytes());
    }
}

/// Appends a timestamped message to the debug log (no-op if debug logging is disabled).
/// Rotates the file at 80,000 lines by dropping the oldest 10,000 lines. New
/// entries are ASCII-only.
/// Uses try_lock to avoid blocking callers on high-frequency paths (e.g., CGEventTap
/// callback) — if the preferences mutex is contended, the log message is silently dropped.
pub fn write_debug_log(state: &crate::AppState, message: &str) {
    let enabled = state
        .preferences
        .try_lock()
        .map(|p| p.debug_logging)
        .unwrap_or(false);
    if !enabled {
        return;
    }

    write_debug_log_forced(message);
}

/// Test-only global lock that serializes any test which mutates the
/// `DISPLAY_DJ_CONFIG_DIR` env var. Multiple test modules
/// (display::tests, wallpaper::tests, etc.) point this env var at their
/// own tempdir; without a shared lock they race because env vars are
/// process-global. Each tempdir helper must acquire this same lock.
#[cfg(test)]
pub(crate) static TEST_CONFIG_DIR_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Returns the app's config directory (creates it if it doesn't exist).
///
/// In tests, the `DISPLAY_DJ_CONFIG_DIR` env var can override the default location
/// so disk-write tests don't pollute the dev's real config dir.
pub(crate) fn config_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("DISPLAY_DJ_CONFIG_DIR") {
        let dir = PathBuf::from(override_dir);
        std::fs::create_dir_all(&dir).ok();
        return dir;
    }
    let dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("display-dj");
    std::fs::create_dir_all(&dir).ok();
    dir
}

/// Returns the path to the preferences.json file.
fn preferences_path() -> PathBuf {
    config_dir().join("preferences.json")
}

/// Loads preferences from disk, quarantining malformed JSON before using defaults.
/// Runs the legacy monitor-configs migration if needed.
pub fn load_preferences() -> Preferences {
    let path = preferences_path();
    let mut prefs = match std::fs::read_to_string(&path) {
        Ok(content) => match deserialize_preferences(&content) {
            Ok(preferences) => preferences,
            Err(error) => {
                let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S_%3f");
                let invalid_path =
                    config_dir().join(format!("preferences.{}.invalid.json", timestamp));
                if let Err(rename_error) = std::fs::rename(&path, &invalid_path) {
                    log::error!(
                        "failed to quarantine malformed preferences {}: {}",
                        path.display(),
                        rename_error
                    );
                } else {
                    log::error!(
                        "quarantined malformed preferences as {}: {}",
                        invalid_path.display(),
                        error
                    );
                }
                load_preferences_backup().unwrap_or_else(|| {
                    log::error!("no valid preferences backup available; using defaults");
                    Preferences::default()
                })
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let prefs = Preferences::default();
            if let Err(save_error) = save_preferences_to_disk(&prefs) {
                log::error!("failed to create default preferences: {}", save_error);
            }
            prefs
        }
        Err(error) => {
            log::error!("failed to read preferences {}: {}", path.display(), error);
            Preferences::default()
        }
    };
    migrate_monitor_configs_if_needed(&mut prefs);
    migrate_expose_grid_if_needed(&mut prefs);
    if migrate_lock_screen_binding_if_needed(
        &mut prefs,
        cfg!(target_os = "windows"),
        cfg!(target_os = "linux"),
    ) {
        if let Err(error) = save_preferences_to_disk(&prefs) {
            log::error!("failed to persist lock screen binding migration: {error}");
        }
    }
    // Runs after the migrations so migrated values are bounded too (e.g. a
    // legacy `exposeMaxWindows` that squares out to an absurd grid).
    prefs.sanitize();
    prefs
}

/// Loads the last atomically written preferences backup after primary corruption.
fn load_preferences_backup() -> Option<Preferences> {
    let backup_path = config_dir().join("preferences.backup.json");
    let content = std::fs::read_to_string(&backup_path).ok()?;
    match deserialize_preferences(&content) {
        Ok(preferences) => {
            log::warn!("restored preferences from backup {}", backup_path.display());
            Some(preferences)
        }
        Err(error) => {
            log::error!(
                "preferences backup {} is malformed: {}",
                backup_path.display(),
                error
            );
            None
        }
    }
}

/// Deserializes preferences while distinguishing legacy files from new defaults.
fn deserialize_preferences(content: &str) -> Result<Preferences, serde_json::Error> {
    let value: serde_json::Value = serde_json::from_str(content)?;
    let has_lock_binding_marker = value
        .as_object()
        .is_some_and(|object| object.contains_key("lockScreenBindingInitialized"));
    let mut preferences: Preferences = serde_json::from_value(value)?;
    if !has_lock_binding_marker {
        preferences.lock_screen_binding_initialized = false;
    }
    Ok(preferences)
}

/// Atomically persists preferences and a known-good backup.
pub fn save_preferences_to_disk(prefs: &Preferences) -> Result<(), String> {
    let _guard = PREFERENCES_WRITE_LOCK
        .lock()
        .map_err(|_| "preferences write lock poisoned".to_string())?;
    let path = preferences_path();
    let temp_path = path.with_extension("json.tmp");
    let backup_path = path.with_file_name("preferences.backup.json");
    let backup_temp_path = path.with_file_name("preferences.backup.json.tmp");
    let json = serde_json::to_vec_pretty(prefs)
        .map_err(|error| format!("failed to serialize preferences: {}", error))?;

    write_synced_file(&temp_path, &json)?;
    write_synced_file(&backup_temp_path, &json)?;
    replace_file(&backup_temp_path, &backup_path)?;
    replace_file(&temp_path, &path)?;
    sync_parent_directory(&path)?;
    Ok(())
}

/// Writes bytes to a fresh or truncated file and flushes them to stable storage.
fn write_synced_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = std::fs::File::create(path)
        .map_err(|error| format!("failed to create {}: {}", path.display(), error))?;
    file.write_all(bytes)
        .map_err(|error| format!("failed to write {}: {}", path.display(), error))?;
    file.sync_all()
        .map_err(|error| format!("failed to sync {}: {}", path.display(), error))
}

/// Replaces the destination atomically on each supported platform.
#[cfg(not(target_os = "windows"))]
fn replace_file(source: &std::path::Path, destination: &std::path::Path) -> Result<(), String> {
    std::fs::rename(source, destination).map_err(|error| {
        format!(
            "failed to replace {} with {}: {}",
            destination.display(),
            source.display(),
            error
        )
    })
}

/// Replaces the destination atomically through Win32 MoveFileExW.
#[cfg(target_os = "windows")]
fn replace_file(source: &std::path::Path, destination: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let source_wide = source
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let destination_wide = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect::<Vec<_>>();
    unsafe {
        MoveFileExW(
            PCWSTR(source_wide.as_ptr()),
            PCWSTR(destination_wide.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|error| format!("failed to replace {}: {}", destination.display(), error))
}

/// Syncs the containing directory where the platform supports directory handles.
#[cfg(not(target_os = "windows"))]
fn sync_parent_directory(path: &std::path::Path) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    std::fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| format!("failed to sync {}: {}", parent.display(), error))
}

/// Windows replacement uses MOVEFILE_WRITE_THROUGH, so no directory sync follows.
#[cfg(target_os = "windows")]
fn sync_parent_directory(_path: &std::path::Path) -> Result<(), String> {
    Ok(())
}

/// One-time migration: reads old `monitor-configs.json`, converts entries to
/// `MonitorMetadata`, and stores them in `preferences.monitor_configs`.
/// Renames the old file to `.migrated.json` so migration only runs once.
fn migrate_monitor_configs_if_needed(prefs: &mut Preferences) {
    use std::collections::HashMap;

    let old_path = config_dir().join("monitor-configs.json");
    if !old_path.exists() || !prefs.monitor_configs.is_empty() {
        return;
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct OldMonitorConfig {
        id: String,
        name: String,
        sort_order: i32,
        disabled: bool,
    }

    let content = match std::fs::read_to_string(&old_path) {
        Ok(c) => c,
        Err(_) => return,
    };

    let old_configs: HashMap<String, OldMonitorConfig> = match serde_json::from_str(&content) {
        Ok(c) => c,
        Err(_) => return,
    };

    for (_key, old) in old_configs {
        if old.disabled {
            continue; // drop disabled entries during migration
        }
        prefs.monitor_configs.push(MonitorMetadata {
            uid: format!("{}::unknown", old.id),
            api_id: old.id,
            api_name: "unknown".into(),
            label: old.name,
            sort_order: old.sort_order,
            hidden: false,
            brightness_mode: default_brightness_mode(),
        });
    }

    if let Err(error) = save_preferences_to_disk(prefs) {
        log::error!("failed to persist monitor config migration: {}", error);
        return;
    }

    // Rename old file so migration doesn't re-run
    let migrated_path = config_dir().join("monitor-configs.migrated.json");
    std::fs::rename(&old_path, &migrated_path).ok();
}

/// Migrates the legacy `expose_max_windows` (squared total) into the new
/// `expose_columns` / `expose_rows` fields. Runs once: when the old field is
/// present and non-zero, and the new fields are still at their defaults.
fn migrate_expose_grid_if_needed(prefs: &mut Preferences) {
    let old = prefs.tiling.expose_max_windows;
    let defaults = TilingPreferences::default();
    if old == 0 {
        return; // old field not present in the config
    }
    if prefs.tiling.expose_columns != defaults.expose_columns
        || prefs.tiling.expose_rows != defaults.expose_rows
    {
        return; // new fields already set by the user
    }
    let dim = (old as f64).sqrt().round() as u32;
    prefs.tiling.expose_columns = dim;
    prefs.tiling.expose_rows = dim;
    prefs.tiling.expose_max_windows = 0; // clear legacy field
    if let Err(error) = save_preferences_to_disk(prefs) {
        log::error!("failed to persist expose grid migration: {}", error);
    }
}

/// Adds the Windows/Linux lock shortcut once without replacing user bindings.
fn migrate_lock_screen_binding_if_needed(
    prefs: &mut Preferences,
    is_windows: bool,
    is_linux: bool,
) -> bool {
    if prefs.lock_screen_binding_initialized {
        return false;
    }
    prefs.lock_screen_binding_initialized = true;
    if !is_windows && !is_linux {
        return true;
    }

    let key_in_use = prefs
        .key_bindings
        .iter()
        .any(|binding| binding.key == "Ctrl+Alt+Q");
    let command_exists = prefs
        .key_bindings
        .iter()
        .any(|binding| match &binding.command {
            CommandValue::Single(command) => command == "command/system/lockScreen",
            CommandValue::Multiple(commands) => commands
                .iter()
                .any(|command| command == "command/system/lockScreen"),
        });
    if !key_in_use && !command_exists {
        prefs.key_bindings.push(KeyBinding {
            key: "Ctrl+Alt+Q".into(),
            command: CommandValue::Single("command/system/lockScreen".into()),
        });
    }
    true
}

/// Backs up the current preferences file and resets to defaults.
pub fn reset_to_defaults() -> Result<(), String> {
    let now = chrono::Local::now().format("%Y%m%d_%H%M%S");

    // Backup and reset preferences
    let prefs_path = preferences_path();
    if prefs_path.exists() {
        let backup = config_dir().join(format!("preferences.bak_{}.json", now));
        std::fs::copy(&prefs_path, &backup).ok();
    }
    save_preferences_to_disk(&Preferences::default())
}

// -- Tauri commands --

/// Returns the current in-memory preferences to the frontend.
///
/// WARNING: Do NOT use `write_debug_log()` here. This is a sync command called
/// frequently by the frontend. `write_debug_log` locks `state.preferences` to
/// check `debug_logging`, and that extra mutex contention on a sync Tauri command
/// starves the macOS main-thread run-loop — breaking tray icon click events.
/// Use `log::info!` instead.
#[tauri::command]
pub fn get_preferences(state: tauri::State<'_, crate::AppState>) -> Result<Preferences, String> {
    let t0 = std::time::Instant::now();
    // Log START before acquiring the lock (write_debug_log uses try_lock internally,
    // so it works here since we haven't locked yet).
    write_debug_log(&state, "benchmark: get_preferences — START");
    let prefs = state.preferences.lock().map_err(|e| e.to_string())?;
    let result = prefs.clone();
    let elapsed = t0.elapsed().as_secs_f64() * 1000.0;
    let n_monitors = result.monitor_configs.len();
    let n_profiles = result.profiles.len();
    // Drop the lock BEFORE logging the END so write_debug_log can acquire it.
    drop(prefs);
    write_debug_log(
        &state,
        &format!(
            "benchmark: get_preferences — {:.1}ms (in-memory, {} monitors, {} profiles)",
            elapsed, n_monitors, n_profiles,
        ),
    );
    Ok(result)
}

/// Saves updated preferences from the frontend, syncs autostart with the OS, and persists to disk.
///
/// WARNING: This MUST remain `async`. Changing to sync `pub fn` causes Tauri
/// on macOS to run the command on a blocking thread that starves the
/// main-thread run-loop, preventing `on_tray_icon_event` from ever firing —
/// both left-click and right-click on the tray icon stop working entirely.
/// (See dropped commit 57a1704 for the broken version.)
///
/// Note: `write_debug_log()` is safe here (unlike in `get_preferences`) because
/// this is async and only called on explicit user save, so the brief mutex lock
/// does not create contention with the main-thread run-loop.
#[tauri::command]
pub async fn save_preferences(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::AppState>,
    preferences: Preferences,
) -> Result<(), String> {
    // The frontend clamps its own sliders, but this command is also reachable
    // with an arbitrary payload, and the file it writes is hand-editable. Bound
    // everything before it reaches memory or disk.
    let mut preferences = preferences;
    preferences.sanitize();
    write_debug_log(
        &state,
        &format!(
            "save_preferences: show_contrast={} min_brightness={} launch_at_login={} debug_logging={} monitors={} profiles={} night_mode={}",
            preferences.show_contrast,
            preferences.min_brightness,
            preferences.launch_at_login,
            preferences.debug_logging,
            preferences.monitor_configs.len(),
            preferences.profiles.len(),
            preferences.night_mode_schedule.enabled,
        ),
    );

    // Keep the AppState-less tee gate in lock-step with the saved preference
    // so toggling debug logging in Settings takes effect immediately for
    // `log::info!` calls in `core/*` (which can't see `AppState`).
    // Save to disk and update in-memory state first so the UI isn't blocked
    // even if autostart hangs
    let mut current = state.preferences.lock().map_err(|e| e.to_string())?;
    let old_launch_at_login = current.launch_at_login;
    let old_key_bindings = current.key_bindings.clone();
    let old_slideshow = Some(slideshow_signature(&current.wallpaper));
    preferences.last_known_values = current.last_known_values.clone();
    preferences.linux_lock_command = current.linux_lock_command.clone();
    preferences.lock_screen_binding_initialized = current.lock_screen_binding_initialized;
    preferences.wallpaper.slideshow_last_path = current.wallpaper.slideshow_last_path.clone();

    save_preferences_to_disk(&preferences)?;
    log::info!("save_preferences: written to disk");

    *current = preferences.clone();
    drop(current); // release lock before autostart call
    log::info!("save_preferences: in-memory state updated");
    DEBUG_LOG_ENABLED.store(
        preferences.debug_logging,
        std::sync::atomic::Ordering::Relaxed,
    );

    if preferences.key_bindings != old_key_bindings {
        crate::tray::register_shortcuts(&app, &preferences.key_bindings);
        log::info!("save_preferences: global shortcuts re-registered");
    }

    // Sync autostart with OS only when the value actually changed
    // (autostart.enable/disable can hang on some platforms)
    if preferences.launch_at_login != old_launch_at_login {
        log::info!(
            "save_preferences: autostart changed {} -> {}, syncing",
            old_launch_at_login,
            preferences.launch_at_login
        );
        use tauri_plugin_autostart::ManagerExt;
        let autostart = app.autolaunch();
        let result = if preferences.launch_at_login {
            autostart.enable()
        } else {
            autostart.disable()
        };
        if let Err(e) = result {
            // Non-fatal: preferences are already saved, don't fail the whole operation
            log::error!("save_preferences: autostart failed: {}", e);
        }
        log::info!("save_preferences: autostart synced");
    } else {
        log::info!("save_preferences: launch_at_login unchanged, skipping autostart");
    }

    // Apply slideshow changes live (start / restart / stop) instead of waiting
    // for the next app launch. Runs off the async runtime: starting sets the
    // first wallpaper synchronously.
    if old_slideshow.as_ref() != Some(&slideshow_signature(&preferences.wallpaper)) {
        // A settings change starts the slideshow fresh: drop the resume point.
        if let Ok(mut prefs) = state.preferences.lock() {
            prefs.wallpaper.slideshow_last_path = None;
            if let Err(error) = save_preferences_to_disk(&prefs) {
                log::warn!(
                    "save_preferences: failed to clear slideshow last path: {}",
                    error
                );
            }
        }
        let enabled = preferences.wallpaper.slideshow_enabled;
        let app_handle = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            use tauri::Manager;
            let state = app_handle.state::<crate::AppState>();
            if enabled {
                crate::wallpaper::resume_slideshow_if_enabled(&state);
            } else {
                let _ = crate::core::wallpaper::slideshow_stop();
            }
        });
    }

    log::info!("save_preferences: done");
    Ok(())
}

/// Tuple of every wallpaper preference that affects a running slideshow; a
/// change in any field means the slideshow must restart.
///
/// Returns: `(enabled, folder, total_interval_secs, order, fit)`.
fn slideshow_signature(w: &WallpaperPreferences) -> (bool, Option<String>, u64, String, String) {
    (
        w.slideshow_enabled,
        w.slideshow_folder.clone(),
        w.slideshow_interval_total_secs(),
        w.slideshow_order.clone(),
        w.fit.clone(),
    )
}

/// Opens the preferences.json file in the OS default editor.
#[tauri::command]
pub fn open_preferences_file() -> Result<(), String> {
    let path = preferences_path();
    // Ensure the file exists before trying to open it
    if !path.exists() {
        save_preferences_to_disk(&Preferences::default())?;
    }
    open::that(path).map_err(|e| e.to_string())
}

/// Opens the debug.log file in the OS default editor.
#[tauri::command]
pub fn open_debug_log() -> Result<(), String> {
    let path = debug_log_path();
    if !path.exists() {
        std::fs::write(&path, "").ok();
    }
    open::that(path).map_err(|e| e.to_string())
}

/// Opens the app's config directory in the OS file browser.
/// This lets users browse the folder where preferences.json, debug.log, and other
/// app files are stored (e.g. ~/Library/Application Support/display-dj/ on macOS).
#[tauri::command]
pub fn open_app_folder() -> Result<(), String> {
    let dir = config_dir();
    open::that(dir).map_err(|e| e.to_string())
}

/// Set debug_logging in preferences and persist to disk. Used by tray Debug submenu.
pub fn set_debug_logging(state: &crate::AppState, enabled: bool) -> Result<(), String> {
    if let Ok(mut prefs) = state.preferences.lock() {
        prefs.debug_logging = enabled;
        save_preferences_to_disk(&prefs)?;
        if !enabled {
            write_debug_log_unbound("debug logging disabled");
        }
        DEBUG_LOG_ENABLED.store(enabled, std::sync::atomic::Ordering::Relaxed);
        if enabled {
            write_debug_log_unbound("debug logging enabled");
        }
        return Ok(());
    }
    Err("preferences lock poisoned".into())
}

/// Set tiling.enabled in preferences and persist to disk. Used by tray Tiling submenu.
pub fn set_tiling_enabled(state: &crate::AppState, enabled: bool) -> Result<(), String> {
    if let Ok(mut prefs) = state.preferences.lock() {
        prefs.tiling.enabled = enabled;
        save_preferences_to_disk(&prefs)?;
        return Ok(());
    }
    Err("preferences lock poisoned".into())
}

/// Set tiling.expose_enabled in preferences and persist to disk. Used by tray Exposé submenu.
pub fn set_expose_enabled(state: &crate::AppState, enabled: bool) -> Result<(), String> {
    if let Ok(mut prefs) = state.preferences.lock() {
        prefs.tiling.expose_enabled = enabled;
        save_preferences_to_disk(&prefs)?;
        return Ok(());
    }
    Err("preferences lock poisoned".into())
}

/// Returns the app version string with architecture suffix (e.g. "5.0.0 (arm64)").
/// Version is set at compile time; architecture is detected via `std::env::consts::ARCH`.
#[tauri::command]
pub fn get_app_version() -> String {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    };
    format!("{} ({})", env!("APP_VERSION"), arch)
}

/// Returns structured about info for the About panel: version, engine,
/// architecture, OS, build date, and homepage URL.
#[tauri::command]
pub fn get_about_info() -> std::collections::HashMap<String, String> {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    };
    let os = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    };
    let mut info = std::collections::HashMap::new();
    info.insert("version".into(), env!("APP_VERSION").to_string());
    // v7.0.0+ has no sidecar — platform code is vendored in-process under src/core/.
    info.insert("engine".into(), "Tauri + Rust (in-process)".to_string());
    info.insert("arch".into(), arch.to_string());
    info.insert("os".into(), os.to_string());
    info.insert("buildDate".into(), env!("BUILD_DATE").to_string());
    info.insert(
        "homepage".into(),
        "https://github.com/synle/display-dj".to_string(),
    );
    info
}

#[cfg(test)]
mod tests {

    /// Loudness Equalization preference defaults on, including for old configs.
    #[test]
    fn loudness_equalization_preferred_defaults_true() {
        assert!(Preferences::default().loudness_equalization_preferred);
        let p: Preferences = serde_json::from_str("{}").unwrap();
        assert!(p.loudness_equalization_preferred);
    }
    use super::*;

    /// Runs a config test against an isolated process-wide config directory.
    fn with_temp_config_dir(test: impl FnOnce(&std::path::Path)) {
        let _guard = TEST_CONFIG_DIR_LOCK.lock().unwrap();
        let directory = tempfile::tempdir().unwrap();
        std::env::set_var("DISPLAY_DJ_CONFIG_DIR", directory.path());
        test(directory.path());
        std::env::remove_var("DISPLAY_DJ_CONFIG_DIR");
    }

    /// Atomic persistence writes readable primary and backup copies.
    #[test]
    fn atomic_preferences_save_roundtrips_primary_and_backup() {
        with_temp_config_dir(|directory| {
            let mut preferences = Preferences::default();
            preferences.min_brightness = 37;

            save_preferences_to_disk(&preferences).unwrap();

            let primary: Preferences = serde_json::from_str(
                &std::fs::read_to_string(directory.join("preferences.json")).unwrap(),
            )
            .unwrap();
            let backup: Preferences = serde_json::from_str(
                &std::fs::read_to_string(directory.join("preferences.backup.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(primary.min_brightness, 37);
            assert_eq!(backup.min_brightness, 37);
        });
    }

    /// Tray debug toggles update both persisted preferences and unbound logging.
    #[test]
    fn debug_logging_toggle_syncs_global_gate() {
        with_temp_config_dir(|directory| {
            DEBUG_LOG_ENABLED.store(false, std::sync::atomic::Ordering::Relaxed);
            let state = crate::AppState::default();

            set_debug_logging(&state, true).unwrap();
            assert!(DEBUG_LOG_ENABLED.load(std::sync::atomic::Ordering::Relaxed));
            assert!(debug_log_path().exists());

            set_debug_logging(&state, false).unwrap();
            assert!(!DEBUG_LOG_ENABLED.load(std::sync::atomic::Ordering::Relaxed));
            let persisted: Preferences = serde_json::from_str(
                &std::fs::read_to_string(directory.join("preferences.json")).unwrap(),
            )
            .unwrap();
            assert!(!persisted.debug_logging);
        });
    }

    /// State-bound logging preserves the gate and writes through the shared ASCII append path.
    #[test]
    fn write_debug_log_preserves_enabled_gate_and_ascii_output() {
        with_temp_config_dir(|_| {
            let state = crate::AppState::default();
            state.preferences.lock().unwrap().debug_logging = false;
            write_debug_log(&state, "disabled");
            assert!(!debug_log_path().exists());

            state.preferences.lock().unwrap().debug_logging = true;
            write_debug_log(&state, "café → state-bound");
            let text = std::fs::read_to_string(debug_log_path()).unwrap();
            assert!(text.ends_with("caf  state-bound\n"));
            assert_eq!(text.lines().count(), 1);
            assert!(text.is_ascii());
        });
    }

    /// A contended preference lock drops logging rather than blocking the caller.
    #[test]
    fn write_debug_log_skips_contended_preferences() {
        with_temp_config_dir(|_| {
            let state = crate::AppState::default();
            let mut guard = state.preferences.lock().unwrap();
            guard.debug_logging = true;
            write_debug_log(&state, "contended");
            assert!(!debug_log_path().exists());
        });
    }

    /// Rotation leaves a log at the 80,000-line cap untouched.
    #[test]
    fn rotated_log_content_is_noop_at_line_cap() {
        let content = "line\n".repeat(MAX_LOG_LINES);
        assert_eq!(rotated_log_content(&content, LogBoundary::Line), None);
    }

    /// `ascii_log_text` removes every non-ASCII character but keeps newlines.
    #[test]
    fn ascii_log_text_drops_multibyte_characters() {
        assert_eq!(ascii_log_text("café → brew\nnaïve\n"), "caf  brew\nnave\n");
    }

    /// Forced debug writes never leave a multibyte byte in the log file.
    #[test]
    fn write_debug_log_forced_writes_ascii_only() {
        with_temp_config_dir(|_| {
            write_debug_log_forced("café → brew");
            let bytes = std::fs::read(debug_log_path()).unwrap();
            assert!(bytes.iter().all(|byte| byte.is_ascii()));
            let text = std::fs::read_to_string(debug_log_path()).unwrap();
            assert!(text.ends_with("caf  brew\n"));
        });
    }

    /// Rotation drops the oldest 10,000 lines and preserves every kept line.
    #[test]
    fn rotated_log_content_drops_oldest_ten_thousand_lines() {
        let kept = MAX_LOG_LINES + 1 - LOG_LINES_TO_TRIM;
        let content = format!(
            "{}{}",
            "old\n".repeat(LOG_LINES_TO_TRIM),
            "new\n".repeat(kept)
        );
        let rotated = rotated_log_content(&content, LogBoundary::Line).unwrap();
        assert_eq!(rotated.lines().count(), kept);
        assert!(rotated.lines().all(|line| line == "new"));
    }

    /// A multibyte character at the cut boundary survives rotation. The old
    /// byte-offset trim panicked here and aborted the app during startup.
    #[test]
    fn write_debug_log_forced_rotates_multibyte_log_without_panicking() {
        with_temp_config_dir(|_| {
            let path = debug_log_path();
            let kept = MAX_LOG_LINES + 1 - LOG_LINES_TO_TRIM;
            let content = format!(
                "{}{}",
                "old\n".repeat(LOG_LINES_TO_TRIM),
                "→ kept\n".repeat(kept),
            );
            std::fs::write(&path, &content).unwrap();

            write_debug_log_forced("new entry");

            let after = std::fs::read_to_string(&path).unwrap();
            assert!(after.starts_with("→ kept\n"));
            assert!(after.ends_with("new entry\n"));
            assert_eq!(after.lines().count(), kept + 1);
        });
    }

    /// Malformed preferences move aside instead of being overwritten by defaults.
    #[test]
    fn malformed_preferences_are_quarantined() {
        with_temp_config_dir(|directory| {
            std::fs::write(directory.join("preferences.json"), "{not-json").unwrap();

            let preferences = load_preferences();

            assert_eq!(
                preferences.min_brightness,
                Preferences::default().min_brightness
            );
            assert!(!directory.join("preferences.json").exists());
            let invalid_files = std::fs::read_dir(directory)
                .unwrap()
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .ends_with(".invalid.json")
                })
                .collect::<Vec<_>>();
            assert_eq!(invalid_files.len(), 1);
            assert_eq!(
                std::fs::read_to_string(invalid_files[0].path()).unwrap(),
                "{not-json"
            );
        });
    }

    /// A valid backup recovers user settings after primary-file corruption.
    #[test]
    fn malformed_preferences_restore_known_good_backup() {
        with_temp_config_dir(|directory| {
            let mut expected = Preferences::default();
            expected.min_brightness = 37;
            save_preferences_to_disk(&expected).unwrap();
            std::fs::write(directory.join("preferences.json"), "{not-json").unwrap();

            let preferences = load_preferences();

            assert_eq!(preferences.min_brightness, 37);
            assert!(std::fs::read_dir(directory)
                .unwrap()
                .filter_map(Result::ok)
                .any(|entry| entry
                    .file_name()
                    .to_string_lossy()
                    .ends_with(".invalid.json")));
        });
    }

    /// A failed temp-file write leaves the previous primary preferences intact.
    #[test]
    fn failed_preferences_save_preserves_existing_file() {
        with_temp_config_dir(|directory| {
            let original = Preferences::default();
            save_preferences_to_disk(&original).unwrap();
            std::fs::create_dir(directory.join("preferences.json.tmp")).unwrap();
            let mut replacement = Preferences::default();
            replacement.min_brightness = 77;

            assert!(save_preferences_to_disk(&replacement).is_err());

            let persisted: Preferences = serde_json::from_str(
                &std::fs::read_to_string(directory.join("preferences.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(persisted.min_brightness, original.min_brightness);
        });
    }

    /// Defaults expose the expected base controls and conflict-free shortcut set.
    #[test]
    fn test_default_preferences() {
        let prefs = Preferences::default();
        assert!(!prefs.show_individual_displays);
        assert_eq!(prefs.min_brightness, 10);
        assert_eq!(
            prefs.key_bindings.len(),
            if cfg!(target_os = "windows") {
                25
            } else if cfg!(target_os = "macos") {
                24
            } else if cfg!(target_os = "linux") {
                23
            } else {
                22
            }
        );
    }

    /// Windows defaults Tile Snap off to avoid fighting the native Snap UI.
    #[test]
    fn test_tile_snap_platform_defaults() {
        assert!(!default_tile_snap_enabled_for_platform(true));
        assert!(default_tile_snap_enabled_for_platform(false));
    }

    #[test]
    fn test_effective_min_brightness() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.effective_min_brightness(), 10);

        prefs.min_brightness = 20;
        assert_eq!(prefs.effective_min_brightness(), 20);

        // Below absolute floor should clamp to 5
        prefs.min_brightness = 3;
        assert_eq!(prefs.effective_min_brightness(), ABSOLUTE_MIN_BRIGHTNESS);

        prefs.min_brightness = 0;
        assert_eq!(prefs.effective_min_brightness(), ABSOLUTE_MIN_BRIGHTNESS);
    }

    /// Regression: a `minBrightness` above 100 must clamp to 100.
    ///
    /// Every brightness path does `value.clamp(effective_min_brightness(), 100)`,
    /// and `u32::clamp` panics when `min > max`. Before the ceiling was added, a
    /// hand-edited `"minBrightness": 150` panicked the slider, tray, keybinding
    /// and night-mode brightness paths.
    #[test]
    fn test_effective_min_brightness_clamps_above_100() {
        let mut prefs = Preferences::default();

        prefs.min_brightness = 150;
        assert_eq!(
            prefs.effective_min_brightness(),
            ABSOLUTE_MAX_MIN_BRIGHTNESS
        );

        prefs.min_brightness = u32::MAX;
        assert_eq!(
            prefs.effective_min_brightness(),
            ABSOLUTE_MAX_MIN_BRIGHTNESS
        );
    }

    /// Regression: the exact panic the ceiling exists to prevent.
    ///
    /// This mirrors what `set_monitor_brightness` / `tray::execute_command` do.
    /// Without the upper clamp this test panics with "min > max".
    #[test]
    fn test_brightness_clamp_never_panics_for_any_min_brightness() {
        for raw_min in [0u32, 5, 10, 100, 101, 150, 10_000, u32::MAX] {
            let mut prefs = Preferences::default();
            prefs.min_brightness = raw_min;
            let min = prefs.effective_min_brightness();
            assert!(
                min <= 100,
                "effective_min_brightness()={} exceeds the 100 max used by callers",
                min,
            );
            // The call that used to panic.
            let clamped = 50u32.clamp(min, 100);
            assert!((min..=100).contains(&clamped));
        }
    }

    /// DPI prefs default off with a 60-250% band (5% step) and hand-edits clamp to 50-500%.
    #[test]
    fn test_dpi_prefs_default_and_sanitize() {
        let prefs = Preferences::default();
        assert!(!prefs.show_dpi_settings);
        assert_eq!((prefs.dpi_min_percent, prefs.dpi_max_percent), (60, 250));
        assert_eq!(prefs.dpi_step_percent, 5);

        let mut prefs: Preferences =
            serde_json::from_str(r#"{"dpiMinPercent":10,"dpiMaxPercent":900}"#).unwrap();
        prefs.sanitize();
        assert_eq!((prefs.dpi_min_percent, prefs.dpi_max_percent), (50, 500));

        prefs.dpi_min_percent = 150;
        prefs.dpi_max_percent = 100;
        prefs.sanitize();
        assert_eq!((prefs.dpi_min_percent, prefs.dpi_max_percent), (150, 150));
    }

    /// `sanitize()` must bound every user-editable numeric, not just brightness.
    #[test]
    fn test_sanitize_clamps_out_of_range_values() {
        let mut prefs = Preferences::default();
        prefs.min_brightness = 250;
        prefs.tiling.third_ratio = 90;
        prefs.tiling.half_ratio = 0;
        prefs.tiling.gap = 100_000;
        prefs.tiling.expose_columns = 0;
        prefs.tiling.expose_rows = 0;

        prefs.sanitize();

        assert_eq!(prefs.min_brightness, 100);
        // third_ratio must stay under 50 or the center third goes negative.
        assert!(prefs.tiling.third_ratio <= 45, "third_ratio not clamped");
        assert!(prefs.tiling.half_ratio >= 10, "half_ratio not clamped");
        assert!(prefs.tiling.gap <= 200, "gap not clamped");
        // A zero-dimension grid divides by zero in the Exposé layout.
        assert!(prefs.tiling.expose_columns >= 1);
        assert!(prefs.tiling.expose_rows >= 1);
    }

    /// `sanitize()` must be a no-op on values that are already valid.
    #[test]
    fn test_sanitize_leaves_valid_values_untouched() {
        let mut prefs = Preferences::default();
        let before = serde_json::to_string(&prefs).unwrap();
        prefs.sanitize();
        assert_eq!(serde_json::to_string(&prefs).unwrap(), before);
    }

    #[test]
    fn test_preferences_missing_new_fields_uses_defaults() {
        // Simulates loading an old preferences.json that lacks the new fields
        let json = r#"{
            "showIndividualDisplays": true,
            "keyBindings": []
        }"#;
        let prefs: Preferences = serde_json::from_str(json).unwrap();
        assert!(prefs.show_individual_displays);
        assert_eq!(prefs.min_brightness, 10);
    }

    #[test]
    fn test_default_keybindings_keys() {
        let prefs = Preferences::default();
        let keys: Vec<&str> = prefs
            .key_bindings
            .iter()
            .map(|kb| kb.key.as_str())
            .collect();
        assert_eq!(keys[0], "Shift+Escape");
        assert_eq!(keys[1], "Shift+F1");
        assert_eq!(keys[7], "Shift+F11");
        assert_eq!(keys[8], "Shift+F12");
    }

    /// Tiling shortcuts use one paired key/action set with platform-specific modifiers.
    #[test]
    fn test_default_tiling_keybindings_match_platform() {
        let prefs = Preferences::default();
        let actual: Vec<(&str, &str)> = prefs
            .key_bindings
            .iter()
            .filter_map(|binding| match &binding.command {
                CommandValue::Single(command) if command.starts_with("command/tile/") => {
                    Some((binding.key.as_str(), command.as_str()))
                }
                _ => None,
            })
            .collect();
        let expected_prefix = if cfg!(target_os = "macos") {
            "Super+Ctrl"
        } else {
            "Ctrl+Alt"
        };
        let expected: Vec<(String, &str)> = DEFAULT_TILING_BINDINGS
            .iter()
            .map(|(key, command)| (format!("{expected_prefix}+{key}"), *command))
            .collect();

        assert_eq!(actual.len(), expected.len());
        for ((actual_key, actual_command), (expected_key, expected_command)) in
            actual.iter().zip(expected.iter())
        {
            assert_eq!(*actual_key, expected_key);
            assert_eq!(*actual_command, *expected_command);
        }
    }

    /// macOS and Windows map matching platform chords to overview and desktop actions.
    #[test]
    fn test_default_system_keybindings_match_platform() {
        let windows = default_system_keybindings_for_platform(false, true, false);
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0].key, "Ctrl+Alt+Shift+Up");
        match &windows[0].command {
            CommandValue::Single(command) => assert_eq!(command, "command/system/taskView"),
            CommandValue::Multiple(_) => panic!("Task View must dispatch one command"),
        }
        assert_eq!(windows[1].key, "Ctrl+Alt+Shift+Down");
        match &windows[1].command {
            CommandValue::Single(command) => assert_eq!(command, "command/system/showDesktop"),
            CommandValue::Multiple(_) => panic!("show desktop binding should contain one command"),
        }
        assert_eq!(windows[2].key, "Ctrl+Alt+Q");
        match &windows[2].command {
            CommandValue::Single(command) => assert_eq!(command, "command/system/lockScreen"),
            CommandValue::Multiple(_) => panic!("lock screen binding should contain one command"),
        }
        let macos = default_system_keybindings_for_platform(true, false, false);
        assert_eq!(macos.len(), 2);
        assert_eq!(macos[0].key, "Ctrl+Super+Shift+Up");
        assert_eq!(macos[1].key, "Ctrl+Super+Shift+Down");
        let linux = default_system_keybindings_for_platform(false, false, true);
        assert_eq!(linux.len(), 1);
        assert_eq!(linux[0].key, "Ctrl+Alt+Q");
        assert!(default_system_keybindings_for_platform(false, false, false).is_empty());
    }

    /// Existing Windows/Linux preferences gain the lock shortcut exactly once.
    #[test]
    fn migrates_lock_screen_binding_once() {
        let mut prefs = Preferences::default();
        prefs.lock_screen_binding_initialized = false;
        prefs
            .key_bindings
            .retain(|binding| binding.key != "Ctrl+Alt+Q");

        assert!(migrate_lock_screen_binding_if_needed(
            &mut prefs, true, false
        ));
        assert_eq!(
            prefs
                .key_bindings
                .iter()
                .filter(|binding| binding.key == "Ctrl+Alt+Q")
                .count(),
            1
        );
        assert!(!migrate_lock_screen_binding_if_needed(
            &mut prefs, true, false
        ));
    }

    /// Migration preserves an existing user command on the default lock chord.
    #[test]
    fn lock_screen_binding_migration_preserves_key_conflict() {
        let mut prefs = Preferences::default();
        prefs.lock_screen_binding_initialized = false;
        prefs
            .key_bindings
            .retain(|binding| binding.key != "Ctrl+Alt+Q");
        prefs.key_bindings.push(KeyBinding {
            key: "Ctrl+Alt+Q".into(),
            command: CommandValue::Single("command/changeVolume/0".into()),
        });

        assert!(migrate_lock_screen_binding_if_needed(
            &mut prefs, false, true
        ));
        assert_eq!(
            prefs
                .key_bindings
                .iter()
                .filter(|binding| binding.key == "Ctrl+Alt+Q")
                .count(),
            1
        );
    }

    /// Marker-less legacy JSON remains eligible for lock shortcut migration.
    #[test]
    fn legacy_preferences_default_lock_binding_marker_to_false() {
        let prefs = deserialize_preferences(r#"{"keyBindings":[]}"#).unwrap();

        assert!(!prefs.lock_screen_binding_initialized);
    }

    /// Marker text inside a user value cannot suppress the top-level migration.
    #[test]
    fn legacy_preferences_ignore_lock_binding_marker_in_string_value() {
        let prefs = deserialize_preferences(
            r#"{"keyBindings":[],"profiles":[{"name":"lockScreenBindingInitialized"}]}"#,
        )
        .unwrap();

        assert!(!prefs.lock_screen_binding_initialized);
    }

    /// Z-order defaults use Cmd on macOS and Alt on Windows/Linux.
    #[test]
    fn test_default_zorder_keybindings_match_platform() {
        let macos = default_zorder_keybindings_for_platform(true);
        assert_eq!(macos[0].key, "Shift+Ctrl+Super+Left");
        assert_eq!(macos[1].key, "Shift+Ctrl+Super+Right");

        let windows_or_linux = default_zorder_keybindings_for_platform(false);
        assert_eq!(windows_or_linux[0].key, "Shift+Ctrl+Alt+Left");
        assert_eq!(windows_or_linux[1].key, "Shift+Ctrl+Alt+Right");
        match &windows_or_linux[0].command {
            CommandValue::Single(command) => assert_eq!(command, "command/app/moveToBack"),
            CommandValue::Multiple(_) => panic!("move-to-back binding should contain one command"),
        }
        match &windows_or_linux[1].command {
            CommandValue::Single(command) => assert_eq!(command, "command/app/moveToFront"),
            CommandValue::Multiple(_) => {
                panic!("move-to-front binding should contain one command")
            }
        }
    }

    #[test]
    fn test_default_keybindings_f1_f2_commands() {
        // Shift+F1 activates the Focus profile; Shift+F2 activates Daylight.
        let prefs = Preferences::default();
        let commands: Vec<Vec<String>> = prefs
            .key_bindings
            .iter()
            .filter(|kb| kb.key == "Shift+F1" || kb.key == "Shift+F2")
            .map(|kb| match &kb.command {
                CommandValue::Single(cmd) => vec![cmd.clone()],
                CommandValue::Multiple(cmds) => cmds.clone(),
            })
            .collect();
        assert_eq!(
            commands,
            vec![
                vec!["command/changeProfile/Focus".to_string()],
                vec!["command/changeProfile/Daylight".to_string()],
            ]
        );
    }

    /// Night schedule defaults to Focus at night and Daylight at day.
    #[test]
    fn test_night_schedule_default_profiles() {
        let schedule = NightModeSchedule::default();
        assert_eq!(schedule.night_profile, "Focus");
        assert_eq!(schedule.day_profile, "Daylight");
    }

    /// Old preference files without profile fields load the default profiles.
    #[test]
    fn test_night_schedule_missing_profiles_use_defaults() {
        let schedule: NightModeSchedule =
            serde_json::from_str(r#"{"enabled":true,"nightStart":"22:00"}"#).unwrap();
        assert_eq!(schedule.night_profile, "Focus");
        assert_eq!(schedule.day_profile, "Daylight");
    }

    #[test]
    fn test_command_value_single_serialization() {
        let cmd = CommandValue::Single("command/changeBrightness/50".into());
        let json = serde_json::to_string(&cmd).unwrap();
        assert_eq!(json, "\"command/changeBrightness/50\"");
    }

    #[test]
    fn test_command_value_multiple_serialization() {
        let cmd = CommandValue::Multiple(vec![
            "command/changeDarkMode/dark".into(),
            "command/changeBrightness/10".into(),
        ]);
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("command/changeDarkMode/dark"));
        assert!(json.contains("command/changeBrightness/10"));
    }

    #[test]
    fn test_command_value_single_deserialization() {
        let json = "\"command/changeBrightness/100\"";
        let cmd: CommandValue = serde_json::from_str(json).unwrap();
        match cmd {
            CommandValue::Single(s) => assert_eq!(s, "command/changeBrightness/100"),
            _ => panic!("Expected Single variant"),
        }
    }

    #[test]
    fn test_command_value_multiple_deserialization() {
        let json = "[\"command/changeDarkMode/dark\",\"command/changeBrightness/10\"]";
        let cmd: CommandValue = serde_json::from_str(json).unwrap();
        match cmd {
            CommandValue::Multiple(v) => {
                assert_eq!(v.len(), 2);
                assert_eq!(v[0], "command/changeDarkMode/dark");
                assert_eq!(v[1], "command/changeBrightness/10");
            }
            _ => panic!("Expected Multiple variant"),
        }
    }

    #[test]
    fn test_preferences_roundtrip_serialization() {
        let prefs = Preferences::default();
        let json = serde_json::to_string_pretty(&prefs).unwrap();
        let deserialized: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(
            deserialized.show_individual_displays,
            prefs.show_individual_displays
        );
        assert_eq!(deserialized.min_brightness, prefs.min_brightness);
        assert_eq!(deserialized.key_bindings.len(), prefs.key_bindings.len());
    }

    #[test]
    fn test_preferences_camel_case_serialization() {
        let prefs = Preferences::default();
        let json = serde_json::to_string(&prefs).unwrap();
        assert!(json.contains("showIndividualDisplays"));
        assert!(json.contains("minBrightness"));
        assert!(json.contains("keyBindings"));
        assert!(json.contains("monitorConfigs"));
        assert!(json.contains("audioOutputConfigs"));
        // Should NOT contain snake_case
        assert!(!json.contains("show_individual_displays"));
        assert!(!json.contains("min_brightness"));
        assert!(!json.contains("monitor_configs"));
        assert!(!json.contains("audio_output_configs"));
    }

    /// Verifies audio-output aliases use camelCase and survive preference roundtrips.
    #[test]
    fn test_audio_output_metadata_roundtrip() {
        let mut prefs = Preferences::default();
        prefs.audio_output_configs.push(AudioOutputMetadata {
            id: "device-1".into(),
            label: "Desk Speakers".into(),
            state: crate::core::audio_output::AudioOutputDeviceState::Disabled,
            sort_order: Some(1),
        });

        let json = serde_json::to_string(&prefs).unwrap();
        assert!(json.contains("\"audioOutputConfigs\""));
        assert!(json.contains("\"Desk Speakers\""));

        let restored: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.audio_output_configs, prefs.audio_output_configs);
    }

    /// Verifies older alias entries without state remain enabled.
    #[test]
    fn test_audio_output_metadata_missing_state_defaults_enabled() {
        let metadata: AudioOutputMetadata =
            serde_json::from_str(r#"{"id":"device-1","label":"Desk Speakers"}"#).unwrap();

        assert_eq!(
            metadata.state,
            crate::core::audio_output::AudioOutputDeviceState::Enabled
        );
    }

    /// Verifies older preference files default the new audio-output aliases to empty.
    #[test]
    fn test_preferences_missing_audio_output_configs_defaults() {
        let prefs: Preferences = serde_json::from_str("{}").unwrap();
        assert!(prefs.audio_output_configs.is_empty());
        assert_eq!(prefs.last_known_values, LastKnownValues::default());
    }

    #[test]
    fn test_monitor_metadata_serialization() {
        let meta = MonitorMetadata {
            uid: "1::Dell U2723QE".into(),
            api_id: "1".into(),
            api_name: "Dell U2723QE".into(),
            label: "Main Monitor".into(),
            sort_order: 0,
            hidden: false,
            brightness_mode: default_brightness_mode(),
        };
        let json = serde_json::to_string(&meta).unwrap();
        assert!(json.contains("sortOrder"));
        assert!(json.contains("apiId"));
        assert!(json.contains("apiName"));
        assert!(json.contains("brightnessMode"));
        assert!(!json.contains("sort_order"));
        assert!(!json.contains("api_id"));
        assert!(!json.contains("brightness_mode"));
    }

    #[test]
    fn test_monitor_metadata_roundtrip() {
        let meta = MonitorMetadata {
            uid: "builtin::Built-in Display".into(),
            api_id: "builtin".into(),
            api_name: "Built-in Display".into(),
            label: "MacBook Screen".into(),
            sort_order: 0,
            hidden: false,
            brightness_mode: default_brightness_mode(),
        };
        let json = serde_json::to_string(&meta).unwrap();
        let restored: MonitorMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(meta, restored);
    }

    #[test]
    fn test_preferences_with_monitor_configs_roundtrip() {
        let mut prefs = Preferences::default();
        prefs.monitor_configs = vec![
            MonitorMetadata {
                uid: "1::Dell".into(),
                api_id: "1".into(),
                api_name: "Dell".into(),
                label: "Left".into(),
                sort_order: 0,
                hidden: false,
                brightness_mode: default_brightness_mode(),
            },
            MonitorMetadata {
                uid: "2::LG".into(),
                api_id: "2".into(),
                api_name: "LG".into(),
                label: "".into(),
                sort_order: 1,
                hidden: false,
                brightness_mode: "overlay".into(),
            },
        ];
        let json = serde_json::to_string_pretty(&prefs).unwrap();
        let restored: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.monitor_configs.len(), 2);
        assert_eq!(restored.monitor_configs[0].uid, "1::Dell");
        assert_eq!(restored.monitor_configs[1].label, "");
    }

    #[test]
    fn test_monitor_metadata_deserialization_from_camel_case() {
        let json = r#"{
            "uid": "1::Dell U2723QE",
            "apiId": "1",
            "apiName": "Dell U2723QE",
            "label": "Main Monitor",
            "sortOrder": 3
        }"#;
        let meta: MonitorMetadata = serde_json::from_str(json).unwrap();
        assert_eq!(meta.uid, "1::Dell U2723QE");
        assert_eq!(meta.api_id, "1");
        assert_eq!(meta.api_name, "Dell U2723QE");
        assert_eq!(meta.label, "Main Monitor");
        assert_eq!(meta.sort_order, 3);
        // Missing brightnessMode in old configs must default to "auto"
        // (the soft-overlay fallback feature is opt-in via Settings, but the
        // auto-discovery path is the safe default for everyone).
        assert_eq!(meta.brightness_mode, "auto");
    }

    /// Verifies all four valid brightness_mode values serde-roundtrip cleanly.
    /// Acts as a guard against accidental enum renames — the four strings are
    /// the contract between the Rust backend, the TS frontend, and the
    /// preferences.json on disk.
    #[test]
    fn test_monitor_metadata_brightness_mode_all_modes_roundtrip() {
        for mode in &["auto", "ddc", "gamma", "overlay"] {
            let meta = MonitorMetadata {
                uid: "1::Test".into(),
                api_id: "1".into(),
                api_name: "Test".into(),
                label: "".into(),
                sort_order: 0,
                hidden: false,
                brightness_mode: (*mode).into(),
            };
            let json = serde_json::to_string(&meta).unwrap();
            assert!(
                json.contains(&format!("\"brightnessMode\":\"{}\"", mode)),
                "expected camelCase brightnessMode={} in JSON: {}",
                mode,
                json,
            );
            let restored: MonitorMetadata = serde_json::from_str(&json).unwrap();
            assert_eq!(restored.brightness_mode, *mode);
        }
    }

    /// Verifies an explicit brightnessMode value deserializes from camelCase JSON.
    #[test]
    fn test_monitor_metadata_brightness_mode_deserializes_explicit() {
        let json = r#"{
            "uid": "1::Samsung",
            "apiId": "1",
            "apiName": "Samsung Smart Monitor",
            "label": "",
            "sortOrder": 0,
            "hidden": false,
            "brightnessMode": "overlay"
        }"#;
        let meta: MonitorMetadata = serde_json::from_str(json).unwrap();
        assert_eq!(meta.brightness_mode, "overlay");
    }

    #[test]
    fn test_default_preferences_has_empty_monitor_configs() {
        let prefs = Preferences::default();
        assert!(prefs.monitor_configs.is_empty());
    }

    #[test]
    fn test_preferences_missing_monitor_configs_defaults_to_empty() {
        let json = r#"{
            "showIndividualDisplays": true,
            "keyBindings": []
        }"#;
        let prefs: Preferences = serde_json::from_str(json).unwrap();
        assert!(prefs.monitor_configs.is_empty());
    }

    /// Preferences preserve every default shortcut through JSON serialization.
    #[test]
    fn test_preferences_file_roundtrip() {
        let dir = std::env::temp_dir().join("display-dj-test-prefs");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("test-preferences.json");

        let prefs = Preferences::default();
        let json = serde_json::to_string_pretty(&prefs).unwrap();
        std::fs::write(&path, &json).unwrap();

        let loaded: Preferences =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.min_brightness, 10);
        assert_eq!(loaded.key_bindings.len(), prefs.key_bindings.len());

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_preferences_with_monitor_configs_file_roundtrip() {
        let dir = std::env::temp_dir().join("display-dj-test-configs-v2");
        std::fs::create_dir_all(&dir).ok();
        let path = dir.join("test-preferences.json");

        let mut prefs = Preferences::default();
        prefs.monitor_configs = vec![MonitorMetadata {
            uid: "builtin::Built-in Display".into(),
            api_id: "builtin".into(),
            api_name: "Built-in Display".into(),
            label: "MacBook".into(),
            sort_order: 0,
            hidden: false,
            brightness_mode: default_brightness_mode(),
        }];
        let json = serde_json::to_string_pretty(&prefs).unwrap();
        std::fs::write(&path, &json).unwrap();

        let loaded: Preferences =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(loaded.monitor_configs.len(), 1);
        assert_eq!(loaded.monitor_configs[0].label, "MacBook");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn test_get_app_version() {
        let version = get_app_version();
        assert!(!version.is_empty());
        // Should be a valid semver-like string with arch suffix
        assert!(version.contains('.'));
        assert!(version.contains('('));
        assert!(
            version.contains("arm64") || version.contains("x64"),
            "version should contain arch: {}",
            version
        );
    }

    #[test]
    fn test_malformed_json_returns_default_preferences() {
        let bad_json = "{ not valid json }";
        let result: Preferences = serde_json::from_str(bad_json).unwrap_or_default();
        assert_eq!(result.min_brightness, 10);
    }

    #[test]
    fn test_default_profiles() {
        let prefs = Preferences::default();
        assert_eq!(prefs.profiles.len(), 3);
        assert_eq!(prefs.profiles[0].name, "Presentation");
        assert_eq!(prefs.profiles[1].name, "Focus");
        assert_eq!(prefs.profiles[2].name, "Daylight");
    }

    #[test]
    fn test_profile_serialization() {
        let profile = Profile {
            name: "Test".into(),
            command: CommandValue::Multiple(vec![
                "command/changeBrightness/50".into(),
                "command/changeDarkMode/dark".into(),
            ]),
        };
        let json = serde_json::to_string(&profile).unwrap();
        assert!(json.contains("\"name\""));
        assert!(json.contains("\"command\""));
        assert!(json.contains("command/changeBrightness/50"));
    }

    #[test]
    fn test_profile_deserialization() {
        let json = r#"{
            "name": "Mute",
            "command": "command/changeVolume/0"
        }"#;
        let profile: Profile = serde_json::from_str(json).unwrap();
        assert_eq!(profile.name, "Mute");
        match profile.command {
            CommandValue::Single(s) => assert_eq!(s, "command/changeVolume/0"),
            _ => panic!("Expected Single variant"),
        }
    }

    #[test]
    fn test_profile_missing_name_uses_default() {
        let json = r#"{
            "command": "command/changeVolume/0"
        }"#;
        let profile: Profile = serde_json::from_str(json).unwrap();
        assert_eq!(profile.name, "");
    }

    #[test]
    fn test_preferences_missing_profiles_uses_defaults() {
        let json = r#"{
            "showIndividualDisplays": false,
            "keyBindings": []
        }"#;
        let prefs: Preferences = serde_json::from_str(json).unwrap();
        assert_eq!(prefs.profiles.len(), 3);
        assert_eq!(prefs.profiles[0].name, "Presentation");
    }

    #[test]
    fn test_default_expose_grid_is_2x3() {
        let prefs = Preferences::default();
        assert_eq!(prefs.tiling.expose_columns, 2);
        assert_eq!(prefs.tiling.expose_rows, 3);
        assert_eq!(prefs.tiling.expose_max_windows, 0);
    }

    #[test]
    fn test_expose_grid_new_fields_roundtrip() {
        let mut prefs = Preferences::default();
        prefs.tiling.expose_columns = 2;
        prefs.tiling.expose_rows = 4;
        let json = serde_json::to_string_pretty(&prefs).unwrap();
        // expose_max_windows should NOT appear in serialized output
        assert!(!json.contains("exposeMaxWindows"));
        assert!(json.contains("exposeColumns"));
        assert!(json.contains("exposeRows"));
        let restored: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.tiling.expose_columns, 2);
        assert_eq!(restored.tiling.expose_rows, 4);
    }

    #[test]
    fn test_expose_grid_backward_compat_old_config() {
        // Simulates an old preferences.json that has exposeMaxWindows but not
        // exposeColumns/exposeRows. Serde fills the new fields with defaults.
        let json = r#"{
            "tiling": {
                "enabled": true,
                "exposeEnabled": true,
                "exposeMaxWindows": 25
            }
        }"#;
        let prefs: Preferences = serde_json::from_str(json).unwrap();
        // Old field is deserialized for migration
        assert_eq!(prefs.tiling.expose_max_windows, 25);
        // New fields get defaults since they're missing from the JSON
        assert_eq!(prefs.tiling.expose_columns, 2);
        assert_eq!(prefs.tiling.expose_rows, 3);
    }

    #[test]
    fn test_migrate_expose_grid_from_old_config() {
        let mut prefs = Preferences::default();
        prefs.tiling.expose_max_windows = 25; // old 5x5
        prefs.tiling.expose_columns = 2; // still at default
        prefs.tiling.expose_rows = 3; // still at default
        migrate_expose_grid_if_needed(&mut prefs);
        assert_eq!(prefs.tiling.expose_columns, 5);
        assert_eq!(prefs.tiling.expose_rows, 5);
        assert_eq!(prefs.tiling.expose_max_windows, 0);
    }

    #[test]
    fn test_migrate_expose_grid_skips_when_new_fields_set() {
        let mut prefs = Preferences::default();
        prefs.tiling.expose_max_windows = 25;
        prefs.tiling.expose_columns = 2; // user already set new fields
        prefs.tiling.expose_rows = 4;
        migrate_expose_grid_if_needed(&mut prefs);
        // Should NOT overwrite user's new settings
        assert_eq!(prefs.tiling.expose_columns, 2);
        assert_eq!(prefs.tiling.expose_rows, 4);
    }

    #[test]
    fn test_migrate_expose_grid_skips_when_no_old_field() {
        let mut prefs = Preferences::default();
        // expose_max_windows defaults to 0 (not present in new configs)
        migrate_expose_grid_if_needed(&mut prefs);
        assert_eq!(prefs.tiling.expose_columns, 2);
        assert_eq!(prefs.tiling.expose_rows, 3);
    }

    #[test]
    fn test_default_preferences_has_empty_layout_presets() {
        let prefs = Preferences::default();
        assert!(prefs.layout_presets.is_empty());
    }

    #[test]
    fn test_layout_preset_roundtrip_serialization() {
        let mut prefs = Preferences::default();
        prefs.layout_presets.push(LayoutPreset {
            name: "Coding".into(),
            rules: vec![
                LayoutRule {
                    app_match: "Chrome".into(),
                    layout: "leftHalf".into(),
                    display_index: None,
                },
                LayoutRule {
                    app_match: "VS Code".into(),
                    layout: "rightHalf".into(),
                    display_index: Some(0),
                },
            ],
        });
        let json = serde_json::to_string_pretty(&prefs).unwrap();
        assert!(json.contains("layoutPresets"));
        assert!(json.contains("appMatch"));
        assert!(json.contains("displayIndex"));
        let restored: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.layout_presets.len(), 1);
        assert_eq!(restored.layout_presets[0].name, "Coding");
        assert_eq!(restored.layout_presets[0].rules.len(), 2);
        assert_eq!(restored.layout_presets[0].rules[0].app_match, "Chrome");
        assert_eq!(restored.layout_presets[0].rules[1].display_index, Some(0));
    }

    #[test]
    fn test_preferences_missing_layout_presets_defaults_to_empty() {
        let json = r#"{
            "showIndividualDisplays": false,
            "keyBindings": []
        }"#;
        let prefs: Preferences = serde_json::from_str(json).unwrap();
        assert!(prefs.layout_presets.is_empty());
    }

    #[test]
    fn test_night_mode_schedule_default_has_empty_commands() {
        let schedule = NightModeSchedule::default();
        assert!(schedule.night_commands.is_empty());
        assert!(schedule.day_commands.is_empty());
    }

    #[test]
    fn test_night_mode_schedule_with_commands_roundtrip() {
        let mut prefs = Preferences::default();
        prefs.night_mode_schedule.night_commands = vec![
            "command/changeBrightness/20".into(),
            "command/changeDarkMode/dark".into(),
        ];
        prefs.night_mode_schedule.day_commands = vec![
            "command/changeBrightness/100".into(),
            "command/changeDarkMode/light".into(),
            "command/changeVolume/50".into(),
        ];
        let json = serde_json::to_string_pretty(&prefs).unwrap();
        assert!(json.contains("nightCommands"));
        assert!(json.contains("dayCommands"));
        let restored: Preferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.night_mode_schedule.night_commands.len(), 2);
        assert_eq!(restored.night_mode_schedule.day_commands.len(), 3);
        assert_eq!(
            restored.night_mode_schedule.day_commands[2],
            "command/changeVolume/50"
        );
    }

    #[test]
    fn test_night_mode_schedule_backward_compat_missing_commands() {
        // Old config without nightCommands/dayCommands should default to empty
        let json = r#"{
            "nightModeSchedule": {
                "enabled": true,
                "nightStart": "21:00",
                "nightBrightness": 20,
                "dayStart": "07:00",
                "dayBrightness": 100
            }
        }"#;
        let prefs: Preferences = serde_json::from_str(json).unwrap();
        assert!(prefs.night_mode_schedule.enabled);
        assert!(prefs.night_mode_schedule.night_commands.is_empty());
        assert!(prefs.night_mode_schedule.day_commands.is_empty());
    }

    /// Verifies config_dir() returns a path ending with "display-dj" and that
    /// the directory is created on disk (used by open_app_folder).
    #[test]
    fn test_config_dir_exists_and_named_correctly() {
        let _lock = TEST_CONFIG_DIR_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let previous = std::env::var("DISPLAY_DJ_CONFIG_DIR").ok();
        std::env::remove_var("DISPLAY_DJ_CONFIG_DIR");
        let dir = super::config_dir();
        assert!(dir.ends_with("display-dj"));
        assert!(dir.exists(), "config_dir() should create the directory");
        if let Some(value) = previous {
            std::env::set_var("DISPLAY_DJ_CONFIG_DIR", value);
        }
    }

    /// Verifies WallpaperPreferences defaults to fit="fill" and no current path.
    #[test]
    fn test_wallpaper_preferences_default() {
        let wp = WallpaperPreferences::default();
        assert_eq!(wp.fit, "fill");
        assert!(wp.current_wallpaper_path.is_none());
    }

    /// Verifies WallpaperPreferences serializes/deserializes with camelCase.
    #[test]
    fn test_wallpaper_preferences_roundtrip() {
        let wp = WallpaperPreferences {
            fit: "center".into(),
            current_wallpaper_path: Some("/tmp/wallpaper.jpg".into()),
            per_monitor_wallpapers: Vec::new(),
            slideshow_enabled: false,
            slideshow_folder: None,
            slideshow_interval_minutes: 30,
            slideshow_interval_seconds: 0,
            slideshow_order: "forward".into(),
            slideshow_last_path: None,
        };
        let json = serde_json::to_string(&wp).unwrap();
        assert!(json.contains("currentWallpaperPath"));
        let restored: WallpaperPreferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.fit, "center");
        assert_eq!(
            restored.current_wallpaper_path.as_deref(),
            Some("/tmp/wallpaper.jpg")
        );
    }

    /// Verifies old configs missing the wallpaper field get defaults.
    #[test]
    fn test_preferences_missing_wallpaper_defaults() {
        let json = r#"{
            "showIndividualDisplays": false,
            "keyBindings": []
        }"#;
        let prefs: Preferences = serde_json::from_str(json).unwrap();
        assert_eq!(prefs.wallpaper.fit, "fill");
        assert!(prefs.wallpaper.current_wallpaper_path.is_none());
    }
}

#[cfg(test)]
mod last_known_values_tests {
    use super::*;

    /// Merging overwrites only provided fields and clamps to 100.
    #[test]
    fn merge_overwrites_provided_fields_and_clamps() {
        let mut v = LastKnownValues {
            all_volume: Some(20),
            ..Default::default()
        };
        let mut patch = LastKnownValuesPatch {
            all_brightness: Some(150),
            selected_speaker_id: Some("spk".into()),
            ..Default::default()
        };
        patch.monitor_brightness.insert("uid-1".into(), 70);
        v.merge(patch);
        assert_eq!(v.all_brightness, Some(100));
        assert_eq!(v.all_volume, Some(20));
        assert_eq!(v.monitor_brightness.get("uid-1"), Some(&70));
        assert_eq!(v.selected_speaker_id.as_deref(), Some("spk"));
    }

    /// Serialized form uses camelCase keys and round-trips.
    #[test]
    fn serde_roundtrip_camel_case() {
        let mut v = LastKnownValues::default();
        v.speaker_volume.insert("a".into(), 40);
        let json = serde_json::to_string(&v).unwrap();
        assert!(json.contains("speakerVolume"));
        let back: LastKnownValues = serde_json::from_str(&json).unwrap();
        assert_eq!(back, v);
    }

    /// Hand-edited out-of-range values are clamped by sanitize.
    /// Slideshow total interval combines minutes + seconds and floors at 5s.
    #[test]
    fn slideshow_interval_total_secs_combines_and_floors() {
        let mut w = WallpaperPreferences::default();
        assert_eq!(w.slideshow_interval_total_secs(), 1800);
        w.slideshow_interval_minutes = 1;
        w.slideshow_interval_seconds = 30;
        assert_eq!(w.slideshow_interval_total_secs(), 90);
        w.slideshow_interval_minutes = 0;
        w.slideshow_interval_seconds = 0;
        assert_eq!(w.slideshow_interval_total_secs(), 5);
    }

    /// Changing the interval changes the slideshow signature (triggers restart).
    #[test]
    fn slideshow_signature_changes_with_interval() {
        let a = WallpaperPreferences::default();
        let mut b = a.clone();
        assert_eq!(slideshow_signature(&a), slideshow_signature(&b));
        b.slideshow_interval_seconds = 10;
        assert_ne!(slideshow_signature(&a), slideshow_signature(&b));
    }

    /// sanitize clamps slideshow seconds to 0-59.
    #[test]
    fn sanitize_clamps_slideshow_seconds() {
        let mut p = Preferences::default();
        p.wallpaper.slideshow_interval_seconds = 500;
        p.sanitize();
        assert_eq!(p.wallpaper.slideshow_interval_seconds, 59);
    }

    #[test]
    fn sanitize_clamps_hand_edited_values() {
        let mut p: Preferences =
            serde_json::from_str(r#"{"lastKnownValues":{"allVolume":500,"monitorBrightness":{"x":900},"allContrast":300,"monitorContrast":{"y":700}}}"#).unwrap();
        p.sanitize();
        assert_eq!(p.last_known_values.all_contrast, Some(100));
        assert_eq!(p.last_known_values.monitor_contrast.get("y"), Some(&100));
        assert_eq!(p.last_known_values.all_volume, Some(100));
        assert_eq!(p.last_known_values.monitor_brightness.get("x"), Some(&100));
    }
}
