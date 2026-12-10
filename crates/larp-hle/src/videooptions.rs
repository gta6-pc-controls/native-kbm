//! The video and texture options of the title's own Graphics page
//! (`crate::graphicsmenu`, `docs\graficos-menu.md` "Vídeo e texturas"),
//! in the order and with the names of RDR2's PC settings (`system.xml`
//! groups `video`, `graphics`, `advancedGraphics`), and what each does on
//! this host. No screen of ours: the rows are the title's, either native
//! rows bound to a field of its settings block or rows the page builds
//! with the title's factory (`graphicsmenu::add_extra_rows`). This module
//! gives their texts (`graphicsmenu::register_text_provider`), their values
//! and the application, through the layer's own functions (the ones its
//! F10 menu calls).
//!
//! What the title keeps (build 1.0.2.1, member names read from its parser
//! structures: `video` `0xb8861789` at block `+0x628`, size `0x40`;
//! `graphics` `0x299f3ebe` at `+0x460`, size `0x80`):
//!
//! | block | name | type |
//! |---|---|---|
//! | `+0x638` | `uiOverlay` | bool |
//! | `+0x63c` | `uiResolution` | width, height |
//! | `+0x644` | `adapterIndex` | u32 |
//! | `+0x648` | `outputIndex` | u32 |
//! | `+0x64c` | `refreshRate` | numerator, denominator |
//! | `+0x654` | `resolutionFullscreen` | width, height |
//! | `+0x65c` | `tripleBuffered` | bool |
//! | `+0x660` | `frameRateLimit` | u32 |
//! | `+0x664` | `vSync` | u32, the page's row 0..2 |
//! | `+0x494` | `ambientLightingQuality` | level |
//! | `+0x498` | `anisotropicFiltering` | u32, the page's row 0..4 |
//! | `+0x4d4` | `textureQuality` | level 0..3 |
//!
//! No `windowed`, no `screenWidth/Height(Windowed)`, no aspect ratio: the
//! console build has no window. Those rows are built.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use larp_gpu::display::{self, Adapter, Output};

use crate::graphicsmenu::{ExtraKind, ExtraRow, ExtraSection};

/// One option of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowId {
    Adapter,
    Monitor,
    Resolution,
    RefreshRate,
    AspectRatio,
    ScreenMode,
    VSync,
    TripleBuffer,
    TextureQuality,
    Anisotropic,
    ResolutionScale,
}

/// The rows in RDR2's order (its `system.xml`: `video` first, then the
/// texture rows of `graphics`, then `advancedGraphics.scalingMode`).
pub const ORDER: [RowId; 11] = [
    RowId::Adapter,
    RowId::Monitor,
    RowId::Resolution,
    RowId::RefreshRate,
    RowId::AspectRatio,
    RowId::ScreenMode,
    RowId::VSync,
    RowId::TripleBuffer,
    RowId::TextureQuality,
    RowId::Anisotropic,
    RowId::ResolutionScale,
];

/// Where a row lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A native row of the page, bound to this field of the settings
    /// block, whose label and description keys are these (measured on the
    /// page, `play-nativo.log` of 06/12).
    Field { at: usize, label: u32, desc: u32 },
    /// No row in the title: built by the page (`graphicsmenu::add_extra_rows`).
    Built,
}

/// The fixed part of a row.
struct Fixed {
    /// Its stable name (also the extra row's id).
    name: &'static str,
    /// Its name in RDR2's `system.xml`.
    rdr2: &'static str,
    source: Source,
    label: (&'static str, &'static str),
    about: (&'static str, &'static str),
}

const fn fixed(id: RowId) -> Fixed {
    match id {
        RowId::Adapter => Fixed {
            name: "video_adapter",
            rdr2: "adapterIndex",
            source: Source::Field { at: 0x644, label: 0xff7f_05de, desc: 0xd562_56b3 },
            // Ours, the same as `graphicsmenu::OWN_ROW_TEXTS` for `VID_ADAPTER`.
            label: ("Graphics Card", "Placa de vídeo"),
            about: (
                "The graphics card that renders the game. Takes effect the next time the game starts.",
                "A placa de vídeo que renderiza o jogo. Vale a partir da próxima vez que o jogo abrir.",
            ),
        },
        RowId::Monitor => Fixed {
            name: "video_monitor",
            rdr2: "outputIndex",
            source: Source::Field { at: 0x648, label: 0x51b0_58b3, desc: 0x18ec_72d6 },
            // Ours, the same as `graphicsmenu::OWN_ROW_TEXTS` for `VID_MONITOR`.
            label: ("Monitor", "Monitor"),
            about: (
                "The monitor the game window is shown on.",
                "O monitor em que a janela do jogo aparece.",
            ),
        },
        RowId::Resolution => Fixed {
            name: "video_resolution",
            rdr2: "screenWidth/screenHeight",
            source: Source::Built,
            // Ours, the same as `graphicsmenu::OWN_ROW_TEXTS` for `VID_RESOLUTION`.
            label: ("Resolution", "Resolução"),
            about: (
                "The size, in pixels, of the picture the game outputs. Takes effect the next time the game starts.",
                "O tamanho, em pixels, da imagem que o jogo gera. Vale a partir da próxima vez que o jogo abrir.",
            ),
        },
        RowId::RefreshRate => Fixed {
            name: "video_refresh",
            rdr2: "refreshRateIndex",
            source: Source::Built,
            // Ours, the same as `graphicsmenu::OWN_ROW_TEXTS` for `VID_REFRESH`.
            label: ("Refresh Rate", "Taxa de atualização"),
            about: (
                "How many times per second the monitor redraws the picture. In a window or a borderless window the desktop's rate is used.",
                "Quantas vezes por segundo o monitor redesenha a imagem. Em janela ou janela sem borda, vale a taxa da área de trabalho.",
            ),
        },
        RowId::AspectRatio => Fixed {
            name: "video_aspect",
            rdr2: "aspectRatio",
            source: Source::Built,
            // Ours: the title has no text for it.
            label: ("Aspect Ratio", "Proporção da tela"),
            about: (
                "How the 16:9 picture fills a screen of another shape: kept at 16:9 with black bars, or stretched to fill it.",
                "Como a imagem 16:9 ocupa uma tela de outro formato: mantida em 16:9 com barras pretas ou esticada até preencher.",
            ),
        },
        RowId::ScreenMode => Fixed {
            name: "video_screen_mode",
            rdr2: "windowed",
            source: Source::Built,
            // Ours: the title has no text for it.
            label: ("Display Mode", "Modo de exibição"),
            about: (
                "Shows the game in a window or full screen. Full screen is a borderless window that covers the monitor.",
                "Mostra o jogo em janela ou em tela cheia. A tela cheia é uma janela sem borda que cobre o monitor.",
            ),
        },
        RowId::VSync => Fixed {
            name: "video_vsync",
            rdr2: "vSync",
            source: Source::Field { at: 0x664, label: 0xfb0e_70c2, desc: 0x690e_11f7 },
            // Ours, the same as `graphicsmenu::OWN_ROW_TEXTS` for `VID_VSYNC`.
            label: ("VSync", "VSync"),
            about: (
                "Shows each frame only when the monitor refreshes, which removes screen tearing. It ties the frame rate to the monitor's refresh rate and can add a little input delay.",
                "Mostra cada quadro só quando o monitor se atualiza, o que elimina o tearing (imagem cortada). Prende a taxa de quadros à do monitor e pode acrescentar um pouco de atraso nos controles.",
            ),
        },
        RowId::TripleBuffer => Fixed {
            name: "video_triple_buffer",
            rdr2: "tripleBuffered",
            source: Source::Field { at: 0x65c, label: 0x4399_8925, desc: 0xd06f_3e3c },
            // Ours, the same as `graphicsmenu::OWN_ROW_TEXTS` for `TRIPLE_BUFFER`.
            label: ("Triple Buffering", "Buffer triplo"),
            about: (
                "Uses three frame buffers instead of two. With VSync on it can keep the frame rate steadier, at the cost of some video memory and one more frame of delay. Takes effect the next time the game starts.",
                "Usa três buffers de quadro em vez de dois. Com o VSync ligado, pode deixar a taxa de quadros mais estável, ao custo de um pouco de memória de vídeo e de um quadro a mais de atraso. Vale a partir da próxima vez que o jogo abrir.",
            ),
        },
        RowId::TextureQuality => Fixed {
            name: "texture_quality",
            rdr2: "textureQuality",
            source: Source::Field { at: 0x4d4, label: 0x78f7_6acc, desc: 0xf3ad_0f6f },
            // Ours, the same as `graphicsmenu::OWN_ROW_TEXTS` for `GFX_TXTQ`.
            label: ("Texture Quality", "Qualidade das texturas"),
            about: (
                "Detail of the textures on every surface. Lower levels load coarser textures and use less video memory.",
                "Detalhe das texturas de todas as superfícies. Níveis mais baixos carregam texturas menos detalhadas e usam menos memória de vídeo.",
            ),
        },
        RowId::Anisotropic => Fixed {
            name: "anisotropic_filtering",
            rdr2: "anisotropicFiltering",
            source: Source::Field { at: 0x498, label: 0x19c1_ad65, desc: 0xbc82_3ad0 },
            // Ours, the same as `graphicsmenu::OWN_ROW_TEXTS` for `GFX_ANISOT`.
            label: ("Anisotropic Filtering", "Filtragem anisotrópica"),
            about: (
                "Keeps textures sharp on surfaces seen at a shallow angle, such as a road stretching ahead. Higher values look sharper at a small cost in performance.",
                "Mantém nítidas as texturas de superfícies vistas em ângulo raso, como uma estrada à frente. Valores maiores ficam mais nítidos, com um pequeno custo de desempenho.",
            ),
        },
        RowId::ResolutionScale => Fixed {
            name: "resolution_scale",
            rdr2: "scalingMode",
            source: Source::Field { at: 0x594, label: 0x0bf6_1c5c, desc: 0xc463_1129 },
            // Ours, the same as `graphicsmenu::OWN_ROW_TEXTS` for `AGFX_RESOLUTION_SCALE_MODE`.
            label: ("Resolution Scale", "Escala de resolução"),
            about: (
                "The size the game renders at, as a part of the output resolution; the picture is then scaled up to the output. Lower values run faster and look softer.~n~~n~While DLSS or FSR upscales, the upscaler's mode sets this size instead.",
                "O tamanho em que o jogo renderiza, como fração da resolução de saída; a imagem depois é ampliada até a saída. Valores menores rodam mais rápido e deixam a imagem mais suave.~n~~n~Enquanto o DLSS ou o FSR fazem a ampliação, quem define esse tamanho é o modo do upscaler.",
            ),
        },
    }
}

/// `+0x494`, which the page shows, is `ambientLightingQuality` (not the
/// ambient occlusion inferred before): its texts by its keys
/// (`GFX_AMBLIGHTINGQ` and `GFX_AMBLIGHTINGQ_DESC`), ours, the same as
/// `graphicsmenu::OWN_ROW_TEXTS`.
const AMBIENT_LIGHTING: (u32, u32) = (0x6896_de76, 0x0651_dd7e);
const AMBIENT_LIGHTING_TEXTS: [(&str, &str); 2] = [
    ("Ambient Lighting Quality", "Qualidade da iluminação ambiente"),
    (
        "Quality of the soft, indirect light that fills shaded areas, such as daylight under a roof.",
        "Qualidade da luz suave e indireta que preenche as áreas à sombra, como a claridade do dia embaixo de um telhado.",
    ),
];

fn portuguese() -> bool {
    larp_core::i18n::language().to_ascii_lowercase().starts_with("pt")
}

// ---------------------------------------------------------------- displays

/// What DXGI listed at the last look.
struct Displays {
    adapters: Vec<Adapter>,
    outputs: Vec<Output>,
    /// The output the window is on, else the one asked for, else the first.
    main: Option<usize>,
}

static DISPLAYS: Mutex<Option<Displays>> = Mutex::new(None);

/// Looks at the displays again.
pub fn refresh() {
    let adapters: Vec<Adapter> = display::adapters().into_iter().filter(|a| !a.software).collect();
    let outputs = display::outputs();
    let wanted = crate::settings::kept_value("monitor");
    let main = display::shown_output(&outputs)
        .or_else(|| wanted.and_then(|w| outputs.iter().position(|o| o.name.eq_ignore_ascii_case(&w))))
        .or_else(|| (!outputs.is_empty()).then_some(0));
    *DISPLAYS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Displays { adapters, outputs, main });
}

fn with_displays<T>(f: impl FnOnce(&Displays) -> T) -> T {
    let mut guard = DISPLAYS.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        drop(guard);
        refresh();
        guard = DISPLAYS.lock().unwrap_or_else(|e| e.into_inner());
    }
    f(guard.as_ref().expect("looked at just now"))
}

fn main_output(d: &Displays) -> Option<&Output> {
    d.main.and_then(|i| d.outputs.get(i))
}

// ------------------------------------------------------------ resolutions

/// The sizes the title takes (`larp_game::settings` `resolution`: its own
/// fixed list; another becomes one of these at its start).
fn title_sizes() -> Vec<(u32, u32)> {
    larp_game::settings::SETTINGS
        .iter()
        .find(|s| s.key == "resolution")
        .map(|s| s.choices.iter().map(|c| larp_game::settings::size_of(c.value)).collect())
        .unwrap_or_default()
}

/// The sizes offered: the title's, up to the monitor's (the smallest when
/// none fits), largest first.
fn offered_sizes(monitor: Option<(u32, u32)>) -> Vec<(u32, u32)> {
    let mut all = title_sizes();
    all.sort_unstable_by(|a, b| (b.0 * b.1).cmp(&(a.0 * a.1)));
    let Some((mw, mh)) = monitor.filter(|m| m.0 > 0 && m.1 > 0) else { return all };
    let fit: Vec<(u32, u32)> = all.iter().copied().filter(|&(w, h)| w <= mw && h <= mh).collect();
    if fit.is_empty() { all.last().copied().into_iter().collect() } else { fit }
}

/// The sizes the resolution row was registered with.
static SIZES: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());

fn sizes() -> Vec<(u32, u32)> {
    let mut s = SIZES.lock().unwrap_or_else(|e| e.into_inner());
    if s.is_empty() {
        *s = offered_sizes(with_displays(|d| main_output(d).map(Output::size)));
    }
    s.clone()
}

// ------------------------------------------------------------- the choices

/// A row's values now (English, Portuguese) and the one the host is at.
pub fn choices(id: RowId) -> (Vec<(String, String)>, usize) {
    let two = |a: (&str, &str), b: (&str, &str)| vec![(a.0.to_owned(), a.1.to_owned()), (b.0.to_owned(), b.1.to_owned())];
    match id {
        RowId::Adapter => with_displays(|d| {
            let list = d.adapters.iter().map(|a| (a.name.clone(), a.name.clone())).collect();
            // The card the device is on, else the one asked for the next start.
            let at = display::adapter_in_use()
                .or_else(display::chosen_adapter)
                .and_then(|i| d.adapters.iter().position(|a| a.index == i))
                .unwrap_or(0);
            (list, at)
        }),
        RowId::Monitor => with_displays(|d| {
            let list = d
                .outputs
                .iter()
                .map(|o| {
                    let (w, h) = o.size();
                    let hz = o.refresh_hz.map_or(String::new(), |hz| format!(", {hz} Hz"));
                    let t = format!("Monitor {} ({w} × {h}{hz})", o.index + 1);
                    (t.clone(), t)
                })
                .collect();
            (list, display::shown_output(&d.outputs).or(d.main).unwrap_or(0))
        }),
        RowId::Resolution => {
            let sizes = sizes();
            let monitor = with_displays(|d| main_output(d).map(Output::size));
            let list = sizes
                .iter()
                .map(|&(w, h)| {
                    let native = monitor == Some((w, h));
                    (
                        format!("{w} × {h}{}", if native { " (monitor)" } else { "" }),
                        format!("{w} × {h}{}", if native { " (do monitor)" } else { "" }),
                    )
                })
                .collect();
            let now = crate::settings::option_written("resolution")
                .or_else(|| crate::settings::option_title("resolution"))
                .map(larp_game::settings::size_of);
            (list, now.and_then(|s| sizes.iter().position(|&x| x == s)).unwrap_or(0))
        }
        RowId::RefreshRate => {
            let hz = with_displays(|d| main_output(d).and_then(|o| o.refresh_hz));
            let t = match hz {
                Some(hz) => (format!("{hz} Hz"), format!("{hz} Hz")),
                None => ("Desktop's".to_owned(), "Da área de trabalho".to_owned()),
            };
            (vec![t], 0)
        }
        RowId::AspectRatio => (
            two(("Auto (16:9, black bars)", "Automática (16:9, barras)"), ("Stretch", "Esticar")),
            usize::from(display::stretch()),
        ),
        RowId::ScreenMode => {
            // The window as it is (Alt+Enter switches it too), else as kept.
            let borderless = display::borderless().unwrap_or_else(|| {
                crate::settings::start_option("display_mode") == Some("borderless")
                    || std::env::var("LARP_DISPLAY_MODE").is_ok_and(|v| !v.trim().is_empty() && v.trim() != "windowed")
            });
            (two(("Windowed", "Janela"), ("Full screen (borderless)", "Tela cheia (sem borda)")), usize::from(borderless))
        }
        RowId::VSync => (
            vec![
                ("Off".to_owned(), "Desligada".to_owned()),
                ("On".to_owned(), "Ligada".to_owned()),
                ("Half".to_owned(), "Metade".to_owned()),
            ],
            display::sync_interval().min(2) as usize,
        ),
        RowId::TripleBuffer => (two(("Off", "Desligado"), ("On", "Ligado")), usize::from(display::triple_buffered_wanted())),
        RowId::TextureQuality => (
            ["Low", "Medium", "High", "Ultra"]
                .iter()
                .zip(["Baixa", "Média", "Alta", "Ultra"])
                .map(|(en, pt)| ((*en).to_owned(), pt.to_owned()))
                .collect(),
            texture_level().unwrap_or(3) as usize,
        ),
        RowId::Anisotropic => (
            ["Off", "2x", "4x", "8x", "16x"].iter().zip(["Desligada", "2x", "4x", "8x", "16x"]).map(|(e, p)| ((*e).to_owned(), p.to_owned())).collect(),
            anisotropy_level().unwrap_or(0) as usize,
        ),
        RowId::ResolutionScale => {
            let def = larp_game::settings::SETTINGS.iter().find(|s| s.key == "scaling_mode");
            let list = def.map(|s| s.choices.iter().map(|c| (c.text.to_owned(), c.text.to_owned())).collect()).unwrap_or_default();
            let now = crate::settings::option_written("scaling_mode")
                .or_else(|| crate::settings::option_title("scaling_mode"))
                .map_or(0, |v| v.max(0.0) as usize);
            (list, now)
        }
    }
}

/// Applies choice `i` of row `id` with the layer's own functions (the ones
/// its F10 menu calls). What happened, for the log.
pub fn choose(id: RowId, i: usize) -> String {
    let (list, _) = choices(id);
    let Some((en, _)) = list.get(i).cloned() else {
        return format!("no value {i} (the row has {}): nothing done", list.len());
    };
    // From now on the row shows (and the block copy holds) the user's value.
    mark_explicit(id);
    match id {
        RowId::Adapter => match with_displays(|d| d.adapters.get(i).map(|a| a.index)) {
            Some(index) => {
                display::choose_adapter(Some(index));
                let kept = crate::settings::keep_value("adapter", Some(&index.to_string()));
                let now = display::adapter_in_use();
                format!(
                    "{en} (DXGI {index}): {}{}",
                    if now == Some(index) { "the device is already on it" } else { "the device is made on it at the next start" },
                    if kept { ", kept" } else { "" }
                )
            }
            None => "the card is gone".to_owned(),
        },
        RowId::Monitor => match with_displays(|d| d.outputs.get(i).cloned()) {
            Some(o) => {
                let kept = crate::settings::keep_value("monitor", Some(&o.name));
                let now = display::move_to(&o);
                format!(
                    "{en} {}: {}{}",
                    o.name,
                    if now { "the window moves there now" } else { "no window yet: it starts there" },
                    if kept { ", kept for the next start" } else { "" }
                )
            }
            None => "the monitor is gone".to_owned(),
        },
        RowId::Resolution => match sizes().get(i) {
            Some(&(w, h)) => crate::settings::change_from_title_menu("resolution", larp_game::settings::size(w, h)),
            None => "the size is gone".to_owned(),
        },
        RowId::RefreshRate => "the desktop's rate is used in a window and borderless (change it in Windows)".to_owned(),
        RowId::AspectRatio => {
            let on = i == 1;
            display::set_stretch(on);
            let kept = crate::settings::start_option_from_title_menu("stretch", if on { "1" } else { "0" });
            format!("{en} now; {kept}")
        }
        RowId::ScreenMode => {
            let borderless = i == 1;
            let kept =
                crate::settings::start_option_from_title_menu("display_mode", if borderless { "borderless" } else { "windowed" });
            // At once even when the kept value is the same (Alt+Enter may
            // have switched the window since).
            let now = larp_gpu::set_borderless(borderless);
            format!("{en}{}; {kept}", if now { " now" } else { " (no window yet)" })
        }
        RowId::VSync => {
            display::set_sync_interval(i as u32);
            let kept = crate::settings::keep_value("vsync", Some(&i.to_string()));
            format!("{en} (present interval {i}) now{}", if kept { ", kept for the next start" } else { "" })
        }
        RowId::TripleBuffer => {
            display::set_triple_buffered(i == 1);
            let kept = crate::settings::keep_value("triple_buffer", Some(&i.to_string()));
            format!("{en}: {} back buffers from the next start{}", if i == 1 { 3 } else { 2 }, if kept { ", kept" } else { "" })
        }
        RowId::TextureQuality => {
            let drop = texture_drop_of(i as u32);
            let field = crate::settings::change_from_title_menu("texture_quality", i as f64);
            let detail = crate::settings::change_from_title_menu("texture_detail", f64::from(drop));
            format!("{en}: the game's field: {field}; streamed textures {drop} level(s) down: {detail}")
        }
        RowId::Anisotropic => {
            display::set_anisotropy(Some(i as u32));
            let kept = crate::settings::keep_value("anisotropy", Some(&i.to_string()));
            format!("{en}{}", if kept { ", kept for the next start" } else { "" })
        }
        RowId::ResolutionScale => crate::settings::change_from_title_menu("scaling_mode", i as f64),
    }
}

// ----------------------------------------------------------- native rows

/// The row of a settings block field, if it is one of these.
pub fn row_for_field(field: usize) -> Option<RowId> {
    ORDER.into_iter().find(|&id| matches!(fixed(id).source, Source::Field { at, .. } if at == field))
}

/// The range a native row's number takes (for its `0x98d4ab8`/`0x98d4abc`
/// components, which the adapter and monitor rows lack).
pub fn field_range(field: usize) -> Option<(i32, i32)> {
    let id = row_for_field(field)?;
    Some((0, choices(id).0.len().saturating_sub(1) as i32))
}

/// The rows the user chose a value for (a bit per [`RowId`]): on the page
/// this run, kept in the menu file, or fixed by the environment.
static EXPLICIT: AtomicU32 = AtomicU32::new(0);

/// Row `id` has a value the user asked for.
fn mark_explicit(id: RowId) {
    EXPLICIT.fetch_or(1 << id as u32, Ordering::Relaxed);
}

fn is_explicit(id: RowId) -> bool {
    EXPLICIT.load(Ordering::Relaxed) & (1 << id as u32) != 0
}

/// The number a native row should show, written into the row and into the
/// block copy it is bound to (which the title's "save settings?" applies):
/// the host's value (the monitor the window is on, the present interval,
/// the texture level and anisotropy the layer applies), but only for a row
/// the user chose a value for. `None`: the title's own value stays, so a
/// row nobody touched never puts the layer's default into the title's
/// block (the VSync row wrote `+0x664` 2 -> 0 on every save, 07/12).
pub fn field_shown(field: usize) -> Option<u32> {
    let id = row_for_field(field)?;
    shown_for(id, is_explicit(id))
}

/// [`field_shown`] for row `id`, given whether the user chose its value.
fn shown_for(id: RowId, explicit: bool) -> Option<u32> {
    match id {
        RowId::ResolutionScale => None,
        // Already only a value the user set (the menu file or the environment).
        RowId::TextureQuality => texture_level(),
        RowId::Anisotropic => anisotropy_level(),
        _ if !explicit => None,
        id => Some(choices(id).1 as u32),
    }
}

/// The page changed a native row's field to `raw` (the 4 bytes bound;
/// for the toggle, its low byte): applied as RDR2 applies it, with the
/// layer's functions. `Some(what happened)`: handled (the page's generic
/// bridge should not give it again); `None`: not one of these rows.
pub fn field_changed(field: usize, raw: u32) -> Option<String> {
    let id = row_for_field(field)?;
    let value = if id == RowId::TripleBuffer { raw & 0xff } else { raw };
    let said = choose(id, value as usize);
    tracing::info!("video options: page row {} (+{field:#x}) = {value}: {said}", fixed(id).rdr2);
    Some(said)
}

// -------------------------------------------------------------- built rows

macro_rules! built {
    ($read:ident, $write:ident, $id:expr) => {
        fn $read() -> i32 {
            choices($id).1 as i32
        }
        fn $write(i: i32) {
            let said = choose($id, i.max(0) as usize);
            tracing::info!("video options: page row {} = {i}: {said}", fixed($id).rdr2);
        }
    };
}
built!(read_resolution, write_resolution, RowId::Resolution);
built!(read_refresh, write_refresh, RowId::RefreshRate);
built!(read_aspect, write_aspect, RowId::AspectRatio);
built!(read_screen_mode, write_screen_mode, RowId::ScreenMode);

/// The rows the title does not have, for the page to build
/// (`graphicsmenu::add_extra_rows`), after the monitor row, in RDR2's order.
pub fn extra_rows() -> Vec<ExtraRow> {
    let make = |id: RowId, read: fn() -> i32, write: fn(i32)| {
        let f = fixed(id);
        ExtraRow {
            id: f.name,
            section: ExtraSection::Video,
            after: Some(0x648),
            label: (f.label.0.to_owned(), f.label.1.to_owned()),
            about: (f.about.0.to_owned(), f.about.1.to_owned()),
            kind: ExtraKind::Stepper(choices(id).0),
            read,
            write,
        }
    };
    vec![
        make(RowId::Resolution, read_resolution, write_resolution),
        make(RowId::RefreshRate, read_refresh, write_refresh),
        make(RowId::AspectRatio, read_aspect, write_aspect),
        make(RowId::ScreenMode, read_screen_mode, write_screen_mode),
    ]
}

// ------------------------------------------------------------------ state

/// The texture row's level (0..3) as the layer's texture detail.
const fn texture_drop_of(level: u32) -> u32 {
    match level {
        3.. => 0,
        2 => 1,
        _ => 2,
    }
}

/// The texture row's level from the layer's texture detail, if it is set.
fn texture_level() -> Option<u32> {
    let drop = crate::settings::option_written("texture_detail")? as u32;
    Some(match drop {
        0 => 3,
        1 => 2,
        _ => 1,
    })
}

/// The anisotropy level asked for (0 off .. 4 16x): `LARP_ANISOTROPY`,
/// else the kept one; none: the title's own.
fn anisotropy_level() -> Option<u32> {
    std::env::var("LARP_ANISOTROPY")
        .ok()
        .and_then(|v| parse_anisotropy(&v))
        .or_else(|| crate::settings::kept_value("anisotropy").and_then(|v| parse_anisotropy(&v)))
}

fn parse_anisotropy(v: &str) -> Option<u32> {
    let v = v.trim().trim_end_matches(['x', 'X']);
    match v.parse::<u32>().ok()? {
        n @ 0..=4 => Some(n),
        8 => Some(3),
        16 => Some(4),
        _ => None,
    }
}

/// The environment fixes this (a non-empty value).
fn env_set(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| !v.trim().is_empty())
}

fn parse_vsync(v: &str) -> Option<u32> {
    match v.trim().to_ascii_lowercase().as_str() {
        "0" | "off" => Some(0),
        "1" | "on" => Some(1),
        "2" | "half" => Some(2),
        _ => None,
    }
}

// ------------------------------------------------------------------ start

/// At the settings' load (`crate::settings::load`): the choices kept in
/// the menu file (or fixed by the environment) applied before the window
/// and the samplers are made, the rows the title lacks given to the page,
/// the texts given to the text service, and the displays logged.
pub fn loaded() {
    let vsync = std::env::var("LARP_VSYNC")
        .ok()
        .and_then(|v| parse_vsync(&v))
        .or_else(|| crate::settings::kept_value("vsync").and_then(|v| parse_vsync(&v)));
    if let Some(v) = vsync {
        display::set_sync_interval(v);
        mark_explicit(RowId::VSync);
    }
    let aniso = anisotropy_level();
    if aniso.is_some() {
        display::set_anisotropy(aniso);
    }
    // For the device and the swap chain, made after this.
    if let Some(index) = crate::settings::kept_value("adapter").and_then(|v| v.trim().parse::<u32>().ok()) {
        display::choose_adapter(Some(index));
        mark_explicit(RowId::Adapter);
    }
    if env_set("LARP_ADAPTER") {
        mark_explicit(RowId::Adapter);
    }
    let triple = crate::settings::kept_value("triple_buffer");
    if triple.as_deref() == Some("1") {
        display::set_triple_buffered(true);
    }
    if triple.is_some() || env_set("LARP_TRIPLE_BUFFER") {
        mark_explicit(RowId::TripleBuffer);
    }
    refresh();
    let monitor = std::env::var("LARP_MONITOR")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| crate::settings::kept_value("monitor"));
    if monitor.is_some() {
        mark_explicit(RowId::Monitor);
    }
    if let Some(m) = monitor {
        let name = with_displays(|d| match m.trim().parse::<usize>() {
            Ok(n) => d.outputs.get(n.saturating_sub(1)).map(|o| o.name.clone()),
            Err(_) => Some(m.trim().to_owned()),
        });
        if let Some(name) = name {
            display::want_monitor(&name);
        }
    }
    crate::graphicsmenu::register_text_provider(provided_text);
    crate::graphicsmenu::add_extra_rows(extra_rows());
    with_displays(|d| {
        let adapters: Vec<String> = d.adapters.iter().map(|a| format!("{} {} ({} MiB)", a.index, a.name, a.memory_mb)).collect();
        let outputs: Vec<String> = d
            .outputs
            .iter()
            .map(|o| {
                let (w, h) = o.size();
                format!(
                    "{} {} on adapter {} ({w}x{h}, {} Hz, {} modes, largest {})",
                    o.index + 1,
                    o.name,
                    o.adapter,
                    o.refresh_hz.map_or("?".to_owned(), |hz| hz.to_string()),
                    o.modes.len(),
                    o.sizes().first().map_or("?".to_owned(), |s| format!("{}x{}", s.0, s.1))
                )
            })
            .collect();
        tracing::info!(
            "video options: adapters: {}; monitors: {}; resolutions offered: {}; vsync {}, anisotropy {}",
            adapters.join(", "),
            outputs.join("; "),
            sizes().iter().map(|(w, h)| format!("{w}x{h}")).collect::<Vec<_>>().join(" "),
            vsync.map_or("the layer's own (off)".to_owned(), |v| format!("interval {v}")),
            match aniso {
                None => "the game's own".to_owned(),
                Some(0) => "off".to_owned(),
                Some(l) => format!("{}x", 1 << l),
            }
        );
    });
}

// ------------------------------------------------------------------ texts

/// The text of a native row's label or description key (the title's
/// keys, which no text database of the console build has), in the layer's
/// language. For `graphicsmenu::register_text_provider`.
pub fn provided_text(key: u32) -> Option<&'static str> {
    let pt = portuguese();
    let pick = |t: (&'static str, &'static str)| if pt { t.1 } else { t.0 };
    let words: &'static str = if key == AMBIENT_LIGHTING.0 {
        pick(AMBIENT_LIGHTING_TEXTS[0])
    } else if key == AMBIENT_LIGHTING.1 {
        pick(AMBIENT_LIGHTING_TEXTS[1])
    } else {
        let id = ORDER.into_iter().find(|&id| matches!(fixed(id).source, Source::Field { label, desc, .. } if label == key || desc == key))?;
        let f = fixed(id);
        let Source::Field { label, .. } = f.source else { return None };
        if key == label { pick(f.label) } else { pick(f.about) }
    };
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_in_rdr2_order_with_distinct_keys() {
        let mut keys = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for id in ORDER {
            assert!(names.insert(fixed(id).name), "{id:?} name twice");
            if let Source::Field { label, desc, .. } = fixed(id).source {
                assert!(keys.insert(label) && keys.insert(desc), "{id:?} key twice");
            }
        }
        assert!(!keys.contains(&AMBIENT_LIGHTING.0) && !keys.contains(&AMBIENT_LIGHTING.1));
        assert_eq!(ORDER[0], RowId::Adapter);
    }

    #[test]
    fn native_rows_by_field() {
        assert_eq!(row_for_field(0x644), Some(RowId::Adapter));
        assert_eq!(row_for_field(0x648), Some(RowId::Monitor));
        assert_eq!(row_for_field(0x65c), Some(RowId::TripleBuffer));
        assert_eq!(row_for_field(0x664), Some(RowId::VSync));
        assert_eq!(row_for_field(0x4d4), Some(RowId::TextureQuality));
        assert_eq!(row_for_field(0x498), Some(RowId::Anisotropic));
        assert_eq!(row_for_field(0x594), Some(RowId::ResolutionScale));
        assert_eq!(row_for_field(0x4a8), None);
    }

    #[test]
    fn the_same_words_as_the_page_for_the_same_keys() {
        use crate::namehash::joaat;
        let page = crate::graphicsmenu::own_row_text;
        for id in ORDER {
            let f = fixed(id);
            let keys = match (f.source, id) {
                (Source::Field { label, desc, .. }, _) => Some((label, desc)),
                (Source::Built, RowId::Resolution) => Some((joaat("VID_RESOLUTION"), joaat("VID_RESOLUTION_DESC"))),
                (Source::Built, RowId::RefreshRate) => Some((joaat("VID_REFRESH"), joaat("VID_REFRESH_DESC"))),
                _ => None,
            };
            if let Some((label, desc)) = keys {
                assert_eq!(page(label), Some(f.label), "{} label", f.name);
                assert_eq!(page(desc), Some(f.about), "{} description", f.name);
            }
            for w in [f.label.0, f.label.1, f.about.0, f.about.1] {
                assert!(!w.trim().is_empty(), "{}", f.name);
            }
        }
        assert_eq!(page(AMBIENT_LIGHTING.0), Some(AMBIENT_LIGHTING_TEXTS[0]));
        assert_eq!(page(AMBIENT_LIGHTING.1), Some(AMBIENT_LIGHTING_TEXTS[1]));
    }

    #[test]
    fn texts_of_native_keys() {
        assert!(provided_text(0x78f7_6acc).is_some_and(|t| t.contains("ext")));
        assert!(provided_text(AMBIENT_LIGHTING.0).is_some());
        assert!(provided_text(0x1234_5678).is_none());
    }

    #[test]
    fn texture_levels_and_drops() {
        assert_eq!(texture_drop_of(3), 0);
        assert_eq!(texture_drop_of(2), 1);
        assert_eq!(texture_drop_of(1), 2);
        assert_eq!(texture_drop_of(0), 2);
    }

    /// A native row the user never chose a value for shows the title's own
    /// value: nothing is written into the row or its block copy, so the
    /// title's "save settings?" does not apply our default (VSync `+0x664`
    /// 2 -> 0, 07/12). A row the user chose shows the host's value.
    #[test]
    fn unchanged_row_writes_nothing() {
        for id in [RowId::VSync, RowId::Adapter, RowId::Monitor, RowId::TripleBuffer] {
            assert_eq!(shown_for(id, false), None, "{id:?}");
        }
        assert_eq!(shown_for(RowId::ResolutionScale, true), None);
        assert_eq!(shown_for(RowId::VSync, true), Some(display::sync_interval().min(2)));
    }

    #[test]
    fn explicit_rows_are_marked_one_by_one() {
        assert!(!is_explicit(RowId::ScreenMode));
        mark_explicit(RowId::ScreenMode);
        assert!(is_explicit(RowId::ScreenMode));
        assert!(!is_explicit(RowId::AspectRatio));
    }

    #[test]
    fn parses() {
        assert_eq!(parse_anisotropy("16x"), Some(4));
        assert_eq!(parse_anisotropy("2"), Some(2));
        assert_eq!(parse_anisotropy("5"), None);
        assert_eq!(parse_vsync("half"), Some(2));
        assert_eq!(parse_vsync("x"), None);
    }

    #[test]
    fn sizes_up_to_the_monitor() {
        assert!(title_sizes().contains(&(1920, 1080)));
        let s = offered_sizes(Some((2560, 1440)));
        assert_eq!(s.first(), Some(&(2560, 1440)));
        assert!(!s.contains(&(3840, 2160)));
        assert_eq!(offered_sizes(Some((800, 600))), vec![(1280, 720)]);
        assert_eq!(offered_sizes(None).first(), Some(&(3840, 2160)));
        assert!(offered_sizes(None).len() <= 10, "a stepper takes at most 10 values");
    }

    #[test]
    fn built_rows_are_steppers_after_the_monitor() {
        // Without displays (a test runner may have none) the lists still hold.
        for r in [RowId::AspectRatio, RowId::ScreenMode] {
            assert_eq!(choices(r).0.len(), 2);
        }
        assert_eq!(fixed(RowId::Resolution).source, Source::Built);
    }
}
