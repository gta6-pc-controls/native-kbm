//! The title's own "Graphics" page of the settings menu, turned back on
//! natively (study `RE\ui\graficos-gta6.md`, stages G0..G3; build 1.0.2.1,
//! RVAs from the preferred base `0x140000000`). Off by default:
//! `LARP_GRAPHICS_MENU=log` (G0 and the G3 measurement, nothing changed) or
//! `LARP_GRAPHICS_MENU=1` (everything below). No screen of ours: the tab,
//! its rows and its prefabs are the title's.
//!
//! What the title has (read from the 1.0.2.1 binary, `docs\graficos-menu.md`):
//! - A settings category Graphics (id `0x7a62ca2d`, text `0x9a46cdb1`, type
//!   name `"GraphicsSetting"` in `0x324a230`/`0x324a400`) with 20 rows
//!   compiled in, and a block of "advanced" rows of category `0x8ad58210`.
//! - `0x23a5590(provider)` registers the tabs, one `0x23a5790(provider, &id,
//!   name, text, style)` each (controls, inputs, gameplay, display, ui,
//!   camera, audio, account when `0x220ee40()` is 0). Graphics is never
//!   registered: no flag, no platform test, the call is simply not there.
//! - `0x239d470(list, &category)` builds a tab's list: a walk of the rows'
//!   tree with the filter `0x239deb0(walk, node)`, which keeps a row whose
//!   category component (`0x98d5380`, `{id, other id}`) is the tab's;
//!   rows without one take their parent section's verdict.
//! - Each row's `CanRestoreDefault` (`+0x3a`; not `Enabled`, which is `+0x39`
//!   from the condition component `0x98cbba0`, see `ENABLE`) is `0x231f950(&row+0x40) && !0x231fdd0(&row+0x40)`
//!   (`0x23a3870`, `0x23a4e10`, the only callers of both). `0x231f950` is 0
//!   for a row whose data node has flag 4 (`desc+0x1e`) or whose static item
//!   has the component `0x98d5368`, which all 20 Graphics rows have.
//!   `0x231fdd0` compares the bound value with a type's constant
//!   (`0x375d6e0` for type `0xe`, else a visitor through `0x231f9d0`): [I] a
//!   "locked at this value" test.
//! - The binding at `row+0x40` is `{node, parent, value pointer}`: the
//!   member descriptor is `*(node+8)` (static item at `+0`, member offset at
//!   `+0x10`, type at `+0x1c`, flags at `+0x1e`); `0x23a3550` binds the
//!   row's number (`row+0x68`, 4 bytes, type `0xe`) to `*(row+0x50)`.
//!
//! What this module does (all through the title's own functions):
//! - G0 (`log` and `1`): logs the tabs `0x23a5790` registers at each opening
//!   of the settings, and, at each list build, how many tree nodes of each
//!   category the filter saw and kept (the first time, one line per
//!   Graphics/advanced node: label, section, range, disabled mark), and what
//!   `0x231f950`/`0x231fdd0` said for those rows.
//! - G1 (`1`, `LARP_GRAPHICS_MENU_TAB=0` to leave out): at the end of
//!   `0x23a5590`, `0x23a5790(provider, &0x7a62ca2d, joaat("graphics"),
//!   0x9a46cdb1, DEFAULT)`: the tab goes in last, as the title would add it.
//! - G2 (`1`, `LARP_GRAPHICS_MENU_ENABLE=0` to leave out): `0x231f950`
//!   answers 1 and `0x231fdd0` 0 for Graphics/advanced rows (own category,
//!   or none while a Graphics/advanced list is the one built).
//! - G3 (`log` and `1`): each settings block the title applies
//!   (`frame_settings_mgr_apply`, through `crate::settings::applying`) is
//!   compared with the one before and the changed fields logged; the value
//!   each Graphics row is bound to is watched every other frame (through
//!   `crate::settings::asking`) and a change logged, with where the value
//!   lies (in the settings manager's current block or not). With `1` (and
//!   not `LARP_GRAPHICS_MENU_BRIDGE=0`) a change of a row the layer has an
//!   option for is given to that option as the `F10` menu would
//!   (`crate::settings::change_from_title_menu`): preset, desired frame
//!   rate, upscaler (`GFX_FSR`), global illumination, hair, tessellation.
//!   The other rows are only logged.
//!
//! Hook pattern as `crate::menumappings` (the code bytes of build 1.0.2.1
//! are compared before anything is written or called, the `gs:[0x58]`
//! accesses the loader rewrites left out; another build gets no hook and a
//! warning).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};


use crate::namehash::joaat;

const PREFERRED: usize = 0x1_4000_0000;

// ---------------------------------------------------------------------------
// The title's ids.
// ---------------------------------------------------------------------------

/// The Graphics category, its name, text and style (`DEFAULT`: list on the
/// left, no control box), as `0x23a5790` takes them.
const GRAPHICS: u32 = 0x7a62_ca2d;
const GRAPHICS_NAME: u32 = 0xbc09_8ed9;
const GRAPHICS_TEXT: u32 = 0x9a46_cdb1;
const STYLE_DEFAULT: u32 = 0xe4df_46d5;
/// The advanced rows' category (no tab of its own).
const ADVANCED: u32 = 0x8ad5_8210;
const _: () = assert!(joaat("graphics") == GRAPHICS_NAME);
const _: () = assert!(joaat("DEFAULT") == STYLE_DEFAULT);

const CATEGORY_NAMES: [(u32, &str); 11] = [
    (0x1b24_3adf, "controls"),
    (0x8555_6c49, "inputs"),
    (0xbd09_c566, "gameplay"),
    (0x8cb1_18f1, "display"),
    (0xe1fa_e40b, "ui"),
    (0xb2a8_1841, "camera"),
    (0xb866_13ff, "audio"),
    (0x5926_d505, "account"),
    (GRAPHICS, "graphics"),
    (ADVANCED, "advanced"),
    (0x16c6_ca54, "general"),
];

fn category_name(id: u32) -> &'static str {
    CATEGORY_NAMES.iter().find(|c| c.0 == id).map_or("?", |c| c.1)
}

/// A row the layer knows by its label (joaat of the text key): its name,
/// whether the value is a float, the layer's option it goes to when that
/// is not the option of its block field, and its text (English,
/// Portuguese) when the layer's catalogue has none for it.
struct Known {
    label: u32,
    name: &'static str,
    /// The value is a float (else a 32-bit integer).
    float: bool,
    larp: Option<&'static str>,
    text: Option<(&'static str, &'static str)>,
}

const KNOWN: [Known; 8] = [
    Known { label: 0x727f_c65c, name: "GFX_MASTER_QUALITY_PRESET", float: true, larp: None, text: None },
    Known { label: 0x1861_e5a6, name: "GFX_DESIRED_FPS", float: false, larp: Some("frame_rate"), text: None },
    Known { label: 0x0b25_dfcf, name: "GFX_FSR", float: false, larp: Some("upscaler_mode"), text: None },
    Known { label: 0x588b_587f, name: "GFX_GLOBAL_ILLUMINATION_QUALITY", float: false, larp: None, text: None },
    Known { label: 0x3e8c_994e, name: "GFX_HAIR_QUALITY", float: false, larp: None, text: None },
    Known { label: 0x0f98_6bb4, name: "GFX_TESSELLATION", float: false, larp: None, text: None },
    Known { label: 0x2aa5_adda, name: "GFX_GRASS_LOD", float: true, larp: None, text: None },
    Known { label: 0x73c2_58a0, name: "GFX_SOFT_SHADOW", float: false, larp: None, text: None },
];
const _: () = assert!(joaat("GFX_MASTER_QUALITY_PRESET") == KNOWN[0].label);
const _: () = assert!(joaat("GFX_DESIRED_FPS") == KNOWN[1].label);
const _: () = assert!(joaat("GFX_FSR") == KNOWN[2].label);
const _: () = assert!(joaat("GFX_GLOBAL_ILLUMINATION_QUALITY") == KNOWN[3].label);
const _: () = assert!(joaat("GFX_HAIR_QUALITY") == KNOWN[4].label);
const _: () = assert!(joaat("GFX_TESSELLATION") == KNOWN[5].label);
const _: () = assert!(joaat("GFX_GRASS_LOD") == KNOWN[6].label);
const _: () = assert!(joaat("GFX_SOFT_SHADOW") == KNOWN[7].label);

/// Texts the title asks for on the page that are in none of its text
/// databases (`Settings`, `GLOBAL`...: the PC rows' texts were left out of
/// the console build), by key: (English, Portuguese). The section headers
/// (the items' `0x98d5374` text) and the values of the quality rows: their
/// conversion `0xff1c2a78` (`data/ui/loose/valueConversions`, which the
/// console build kept) gives level 0..5 the keys below, which no database has.
/// The headers and the level values are RDR2's words for the same keys
/// (`PM_SCR_GRAPHICS`, `PM_SCR_ADVANCED_GRAPHICS`, `PM_PANE_VID`, the levels
/// of `settings.yldb`/`global.yldb`); the FSR and anisotropy values are ours.
const OWN_TEXTS: [(u32, &str, &str); 19] = [
    (GRAPHICS_TEXT, "Graphics", "Gráficos"),
    (0xe195_934b, "Advanced Graphics", "Gráficos Avançados"),
    // [I] The third section (one item, `0x3e32ae0`), next to the video fields.
    (0x28a4_3c76, "Video", "Vídeo"),
    (0xd4f7_38df, "Low", "Baixo"),
    (0x5c98_9df7, "Medium", "Médio"),
    (0x9c1c_c48d, "High", "Alto"),
    (0x50a5_e9c8, "Ultra", "Ultra"),
    (0xc750_6fee, "Custom", "Personalizado"),
    (0x1a2c_3409, "Special", "Especial"),
    // GFX_FSR's values through conversion 0x3726cccf (see OWN_CONVERSIONS):
    // [I] the AMD FidelityFX quality modes in their API order (the title
    // ships amd_fidelityfx_upscaler_xbox.dll; the row is 0..4).
    (0xca4d_b2f6, "Native AA", "AA nativo"),
    (0xf6b3_594b, "Quality", "Qualidade"),
    (0x993e_1677, "Balanced", "Equilibrado"),
    (0x288a_1603, "Performance", "Desempenho"),
    (0x0ae8_12bf, "Ultra performance", "Desempenho máximo"),
    // +0x498's values (anisotropic filtering, 0..4) through 0x6959b361.
    (0x4d9e_65d0, "Off", "Desligada"),
    (0x5724_2f20, "2x", "2x"),
    (0x7293_4c22, "4x", "4x"),
    (0x8525_72c6, "8x", "8x"),
    (0xd381_1004, "16x", "16x"),
];

/// Rows whose value conversion the console build removed from the registry
/// (`data/ui/loose/valueConversions`: `GFX_FSR` names `0x5921450d`, the
/// `+0x498` row `0xa24f3f28`, neither is there), by block field: the
/// conversion the row gets instead. Both are conversions the console build
/// kept but nothing uses (no reference in the code, the UI data or the
/// settings items; every text key of theirs is in no text database, of any
/// language): the PC rows' own, left behind. Their keys get our words
/// (`OWN_TEXTS`).
const OWN_CONVERSIONS: [(usize, u32); 2] = [(0x4a4, 0x3726_cccf), (0x498, 0x6959_b361)];

/// Kept-but-unused conversions of the registry for the rows other modules
/// add (`add_extra_rows`): id and their value keys (value i -> key i), each
/// key in no text database. Taken in order, one per stepper row.
const CONVERSION_POOL: [(u32, &[u32]); 7] = [
    (0x6d12_6853, &[0x3ee7_fd18, 0x2c1d_9043, 0xe15b_d158, 0x3d5d_fbcb, 0x1bb3_7a9b, 0x6829_2fdc, 0x4a99_5f1d, 0x7e01_b79a, 0x2440_3d9d, 0xf4c2_b832]),
    (0xba02_916a, &[0xf452_850b, 0x1f20_daa7, 0x50ee_be42, 0xc3c9_a40a, 0x928b_c18f]),
    (0x047a_381f, &[0x16d2_d2a8, 0x5e35_197b, 0xe36a_a248, 0x86f0_b991]),
    (0x6c49_eca4, &[0x5837_d4e5, 0x0b86_b9ba, 0x7b5d_5314]),
    (0x84cb_f115, &[0x980e_f3b7, 0x7c99_412f, 0x54a5_0bdc]),
    (0x9596_cb17, &[0xe0f5_4dd7, 0x86ed_ef8f, 0xdce7_1386]),
    (0xecda_51ad, &[0x9fbe_cd41, 0xc0e7_74ba]),
];

/// Our words for the label and description keys the page's rows carry: the
/// title kept the PC page's keys (`GFX_TXTQ`, `AGFX_WATERREFLECTION`...) but
/// none of their texts, so the player's copy has nothing to read. Key ->
/// (English, Portuguese), written for this port: what each row does here
/// (the video rows are the layer's, `crate::videooptions`; the others are
/// the title's settings block). Short technical labels are the common terms.
const OWN_ROW_TEXTS: [(u32, &str, &str); 78] = [
    (joaat("VID_VSYNC"), "VSync", "VSync"),
    (joaat("VID_VSYNC_DESC"), "Shows each frame only when the monitor refreshes, which removes screen tearing. It ties the frame rate to the monitor's refresh rate and can add a little input delay.", "Mostra cada quadro só quando o monitor se atualiza, o que elimina o tearing (imagem cortada). Prende a taxa de quadros à do monitor e pode acrescentar um pouco de atraso nos controles."),
    (joaat("TRIPLE_BUFFER"), "Triple Buffering", "Buffer triplo"),
    (joaat("TRIPLE_BUFFER_DESC"), "Uses three frame buffers instead of two. With VSync on it can keep the frame rate steadier, at the cost of some video memory and one more frame of delay. Takes effect the next time the game starts.", "Usa três buffers de quadro em vez de dois. Com o VSync ligado, pode deixar a taxa de quadros mais estável, ao custo de um pouco de memória de vídeo e de um quadro a mais de atraso. Vale a partir da próxima vez que o jogo abrir."),
    (joaat("VID_RESOLUTION"), "Resolution", "Resolução"),
    (joaat("VID_RESOLUTION_DESC"), "The size, in pixels, of the picture the game outputs. Takes effect the next time the game starts.", "O tamanho, em pixels, da imagem que o jogo gera. Vale a partir da próxima vez que o jogo abrir."),
    (joaat("VID_REFRESH"), "Refresh Rate", "Taxa de atualização"),
    (joaat("VID_REFRESH_DESC"), "How many times per second the monitor redraws the picture. In a window or a borderless window the desktop's rate is used.", "Quantas vezes por segundo o monitor redesenha a imagem. Em janela ou janela sem borda, vale a taxa da área de trabalho."),
    (joaat("VID_MONITOR"), "Monitor", "Monitor"),
    (joaat("VID_MONITOR_DESC"), "The monitor the game window is shown on.", "O monitor em que a janela do jogo aparece."),
    (joaat("VID_ADAPTER"), "Graphics Card", "Placa de vídeo"),
    (joaat("VID_ADAPTER_DESC"), "The graphics card that renders the game. Takes effect the next time the game starts.", "A placa de vídeo que renderiza o jogo. Vale a partir da próxima vez que o jogo abrir."),
    (joaat("AGFX_WATERSIM"), "Water Simulation Quality", "Qualidade da simulação da água"),
    (joaat("AGFX_WATERSIM_DESC"), "Detail of the simulated water surface: waves, ripples and splashes.", "Detalhe da superfície simulada da água: ondas, marolas e respingos."),
    (joaat("AGFX_WATERREFRACTION"), "Water Refraction Quality", "Qualidade da refração da água"),
    (joaat("AGFX_WATERREFRACTION_DESC"), "Quality of the light bent by the water surface, such as the wavy view of what lies beneath it.", "Qualidade da luz desviada pela superfície da água, como a vista ondulada do que está embaixo dela."),
    (joaat("AGFX_WATERREFLECTION"), "Water Reflection Quality", "Qualidade dos reflexos na água"),
    (joaat("AGFX_WATERREFLECTION_DESC"), "Quality of the sky, buildings and lights mirrored on the water surface.", "Qualidade do céu, dos prédios e das luzes refletidos na superfície da água."),
    (joaat("AGFX_VOLUMETRICS_RAYQ"), "Distant Volumetric Resolution", "Resolução volumétrica ao longe"),
    (joaat("AGFX_VOLUMETRICS_RAYQ_DESC"), "Sampling detail of fog, haze and clouds far from the camera. Higher values give smoother distant skies at a cost in performance.", "Detalhe da amostragem de neblina, névoa e nuvens longe da câmera. Valores maiores deixam o céu distante mais suave, com custo de desempenho."),
    (joaat("AGFX_VOLUMETRICS_LIGHTINGQ"), "Volumetric Lighting Quality", "Qualidade da iluminação volumétrica"),
    (joaat("AGFX_VOLUMETRICS_LIGHTINGQ_DESC"), "Quality of the light seen inside fog and haze, such as sunbeams through clouds or the glow around street lamps.", "Qualidade da luz vista dentro da neblina e da névoa, como feixes de sol entre as nuvens ou o halo em volta dos postes."),
    (joaat("GFX_TREE_TESS"), "Tree Tessellation", "Tesselação das árvores"),
    (joaat("GFX_TREE_TESS_DESC"), "Extra geometry on tree trunks seen up close, for rounder and more detailed bark.", "Geometria extra nos troncos vistos de perto, para uma casca mais arredondada e detalhada."),
    (joaat("AGFX_TREEQ"), "Tree Quality", "Qualidade das árvores"),
    (joaat("AGFX_TREEQ_DESC"), "How far trees and plants keep their full detail before simpler stand-ins take their place.", "Até que distância árvores e plantas mantêm o detalhe completo antes de dar lugar a versões simplificadas."),
    (joaat("AGFX_SHADER_TAA_SHARPENING"), "TAA Sharpening", "Nitidez do TAA"),
    (joaat("AGFX_SHADER_TAA_SHARPENING_DESC"), "Sharpening applied after temporal anti-aliasing.~n~~n~Higher values make edges and textures crisper but can add halos and shimmer; lower values give a softer picture. Available while TAA is on.", "Nitidez aplicada depois da suavização temporal.~n~~n~Valores maiores deixam bordas e texturas mais definidas, mas podem criar halos e cintilação; valores menores dão uma imagem mais suave. Disponível com o TAA ligado."),
    (joaat("GFX_SOFT_SHADOW"), "Soft Shadows", "Sombras suaves"),
    (joaat("GFX_SOFT_SHADOW_DESC"), "Quality of shadow edges. Higher settings soften a shadow's edge the farther it falls from the object casting it.", "Qualidade das bordas das sombras. Opções mais altas suavizam a borda conforme a sombra se afasta do objeto que a projeta."),
    (joaat("AGFX_LSHADOW"), "Long Shadows", "Sombras longas"),
    (joaat("AGFX_LSHADOW_DESC"), "Lets shadows stretch far across the scene when the sun is low, early in the morning and late in the afternoon.", "Deixa as sombras se estenderem longe pela cena quando o sol está baixo, no começo da manhã e no fim da tarde."),
    (joaat("AGFX_SHADOW_GRASS"), "Grass Shadows", "Sombras da grama"),
    (joaat("AGFX_SHADOW_GRASS_DESC"), "Quality of the shadows cast by grass and low plants.", "Qualidade das sombras projetadas pela grama e pela vegetação rasteira."),
    (joaat("AGFX_VOLUMETRICS_VOLUMEQ"), "Near Volumetric Resolution", "Resolução volumétrica de perto"),
    (joaat("AGFX_VOLUMETRICS_VOLUMEQ_DESC"), "Resolution of fog, haze and dust close to the camera.", "Resolução da neblina, da névoa e da poeira perto da câmera."),
    (joaat("AGFX_RESOLUTION_SCALE_MODE"), "Resolution Scale", "Escala de resolução"),
    (joaat("AGFX_RESOLUTION_SCALE_MODE_DESC"), "The size the game renders at, as a part of the output resolution; the picture is then scaled up to the output. Lower values run faster and look softer.~n~~n~While DLSS or FSR upscales, the upscaler's mode sets this size instead.", "O tamanho em que o jogo renderiza, como fração da resolução de saída; a imagem depois é ampliada até a saída. Valores menores rodam mais rápido e deixam a imagem mais suave.~n~~n~Enquanto o DLSS ou o FSR fazem a ampliação, quem define esse tamanho é o modo do upscaler."),
    (joaat("AGFX_POMQUALITY"), "Parallax Occlusion Mapping", "Mapeamento de oclusão por paralaxe"),
    (joaat("AGFX_POMQUALITY_DESC"), "Gives flat surfaces such as paving, gravel and brick an illusion of depth that shifts with the view.", "Dá a superfícies planas, como calçamento, cascalho e tijolos, uma ilusão de profundidade que muda com o ângulo de visão."),
    (joaat("AGFX_PRTLQ"), "Particle Lighting Quality", "Qualidade da iluminação de partículas"),
    (joaat("AGFX_PRTLQ_DESC"), "How finely smoke, dust, sparks and other particles are lit by the lights around them.", "Com que precisão fumaça, poeira, faíscas e outras partículas são iluminadas pelas luzes ao redor."),
    (joaat("AGFX_LODSCALE"), "Geometry Detail Distance", "Distância de detalhe da geometria"),
    (joaat("AGFX_LODSCALE_DESC"), "How far objects such as vehicles, people and street furniture keep their full detail before switching to simpler models.", "Até que distância objetos como veículos, pessoas e mobiliário urbano mantêm o detalhe completo antes de trocar por modelos mais simples."),
    (joaat("GFX_GRASS_LOD"), "Grass Detail Distance", "Distância de detalhe da grama"),
    (joaat("GFX_GRASS_LOD_DESC"), "How far grass is drawn and how dense it stays in the distance.", "Até onde a grama é desenhada e o quanto ela continua densa ao longe."),
    (joaat("GFX_FURDISPLAYQUALITY"), "Fur Quality", "Qualidade da pelagem"),
    (joaat("GFX_FURDISPLAYQUALITY_DESC"), "Rendering quality of fur on animals and of furry materials.", "Qualidade da renderização da pelagem dos animais e de materiais peludos."),
    (joaat("AGFX_DECALQUALITY"), "Decal Quality", "Qualidade dos decalques"),
    (joaat("AGFX_DECALQUALITY_DESC"), "How many marks such as bullet holes, blood and tire tracks stay in the world, and how far away they are drawn.", "Quantas marcas, como buracos de bala, sangue e rastros de pneu, ficam no mundo e de que distância elas são desenhadas."),
    (joaat("GFX_WATERQ"), "Water Quality", "Qualidade da água"),
    (joaat("GFX_WATERQ_DESC"), "Overall quality of water: its surface, reflections and refraction.~n~~n~The Advanced Graphics section has a row for each part.", "Qualidade geral da água: superfície, reflexos e refração.~n~~n~A seção Gráficos Avançados tem uma linha para cada parte."),
    (joaat("GFX_VOLUMETRICSQ"), "Volumetrics Quality", "Qualidade volumétrica"),
    (joaat("GFX_VOLUMETRICSQ_DESC"), "Overall quality of fog, haze, clouds and light shafts.", "Qualidade geral de neblina, névoa, nuvens e feixes de luz."),
    (joaat("GFX_TXTQ"), "Texture Quality", "Qualidade das texturas"),
    (joaat("GFX_TXTQ_DESC"), "Detail of the textures on every surface. Lower levels load coarser textures and use less video memory.", "Detalhe das texturas de todas as superfícies. Níveis mais baixos carregam texturas menos detalhadas e usam menos memória de vídeo."),
    (joaat("GFX_TESSELLATION"), "Tessellation Quality", "Qualidade da tesselação"),
    (joaat("GFX_TESSELLATION_DESC"), "Adds real geometry to surfaces seen up close, so their bumps and edges stand out instead of looking flat.", "Acrescenta geometria de verdade às superfícies vistas de perto, para que relevos e bordas se destaquem em vez de parecerem planos."),
    (joaat("GFX_SHADER_TAA"), "TAA", "TAA"),
    (joaat("GFX_SHADER_TAA_DESC"), "Temporal anti-aliasing: smooths jagged edges by blending each frame with the ones before it.~n~~n~FSR and TAA sharpening need it on.", "Suavização temporal: suaviza bordas serrilhadas misturando cada quadro com os anteriores.~n~~n~O FSR e a nitidez do TAA precisam do TAA ligado."),
    (joaat("GFX_REFELECTIONQ"), "Reflection Quality", "Qualidade dos reflexos"),
    (joaat("GFX_REFELECTIONQ_DESC"), "Resolution of the reflections on shiny and wet surfaces, from polished cars to rain-soaked streets.", "Resolução dos reflexos em superfícies brilhantes e molhadas, de carros encerados a ruas molhadas de chuva."),
    (joaat("GFX_PRTQ"), "Particle Quality", "Qualidade das partículas"),
    (joaat("GFX_PRTQ_DESC"), "Amount and detail of particle effects such as smoke, sparks, debris and rain splashes.", "Quantidade e detalhe dos efeitos de partículas, como fumaça, faíscas, destroços e respingos de chuva."),
    (joaat("GFX_MIRRORQ"), "Mirror Quality", "Qualidade dos espelhos"),
    (joaat("GFX_MIRRORQ_DESC"), "Resolution of the picture mirrors show.", "Resolução da imagem mostrada pelos espelhos."),
    (joaat("GFX_LIGHTINGQ"), "Lighting Quality", "Qualidade da iluminação"),
    (joaat("GFX_LIGHTINGQ_DESC"), "Quality of direct light from the sun, the moon, street lamps, headlights and other light sources.", "Qualidade da luz direta do sol, da lua, dos postes, dos faróis e de outras fontes de luz."),
    (joaat("GFX_MASTER_QUALITY_PRESET"), "Graphics Preset", "Predefinição gráfica"),
    (joaat("GFX_MASTER_QUALITY_PRESET_DESC"), "An overall level for the graphics. Each row on this page still sets its own feature.", "Um nível geral para os gráficos. Cada linha desta página continua ajustando o próprio recurso."),
    (joaat("GFX_ANISOT"), "Anisotropic Filtering", "Filtragem anisotrópica"),
    (joaat("GFX_ANISOT_DESC"), "Keeps textures sharp on surfaces seen at a shallow angle, such as a road stretching ahead. Higher values look sharper at a small cost in performance.", "Mantém nítidas as texturas de superfícies vistas em ângulo raso, como uma estrada à frente. Valores maiores ficam mais nítidos, com um pequeno custo de desempenho."),
    (joaat("GFX_AMBLIGHTINGQ"), "Ambient Lighting Quality", "Qualidade da iluminação ambiente"),
    (joaat("GFX_AMBLIGHTINGQ_DESC"), "Quality of the soft, indirect light that fills shaded areas, such as daylight under a roof.", "Qualidade da luz suave e indireta que preenche as áreas à sombra, como a claridade do dia embaixo de um telhado."),
    (joaat("AGFX_MOTION_BLUR"), "Motion Blur", "Desfoque de movimento"),
    (joaat("AGFX_MOTION_BLUR_DESC"), "Blurs fast-moving objects, and the whole scene while the camera turns quickly.", "Desfoca objetos em movimento rápido e a cena inteira quando a câmera gira depressa."),
    (joaat("AGFX_VOLUMETRICS_UNCLAMP_RES"), "Unlocked Volumetric Resolution", "Resolução volumétrica sem limite"),
    (joaat("AGFX_VOLUMETRICS_UNCLAMP_RES_DESC"), "Lets the detail of fog and clouds grow with the screen resolution instead of stopping at a fixed limit. Sharper clouds at high resolutions, at a cost in performance.", "Deixa o detalhe da neblina e das nuvens crescer junto com a resolução da tela, em vez de parar num limite fixo. Nuvens mais nítidas em resoluções altas, com custo de desempenho."),
];

/// Our words for a key of the page (also `crate::videooptions`'s, for its rows).
pub(crate) fn own_row_text(key: u32) -> Option<(&'static str, &'static str)> {
    OWN_ROW_TEXTS.iter().find(|t| t.0 == key).map(|t| (t.1, t.2))
}

/// Every row of the Graphics page with a label key of the title's:
/// (settings block field, label key, description key or 0). From the
/// items' components (`RE\ui\graficos-gta6-dados\g\items.txt`) and the
/// fields measured on the page (`play-nativo.log`). The page's texts are
/// found from this table by key, so a row has its words whatever path built
/// it (rows made later, when scrolled to, may not pass the hooks that learn
/// texts: `play-desempenho.log` of 06/12 had 7 of 76).
const PAGE_ROWS: [(usize, u32, u32); 69] = [
    (0x494, 0x6896de76, 0x0651dd7e),
    (0x498, 0x19c1ad65, 0xbc823ad0),
    (0x49c, 0x1861e5a6, 0xd9331a9f),
    (0x4a0, 0x89163eb1, 0x713dc7eb),
    (0x4a4, 0x0b25dfcf, 0xda15102a),
    (0x4a8, 0x588b587f, 0x1c34418e),
    (0x4ac, 0x727fc65c, 0x07baef5d),
    (0x4b0, 0x3e8c994e, 0x5c7bb3e9),
    (0x4b4, 0x3fd45547, 0x4c716b1d),
    (0x4b8, 0x82cba269, 0x2fe9195e),
    (0x4bc, 0xb96bda6d, 0x104ac344),
    (0x4c0, 0x544b440f, 0x965f44b5),
    (0x4c4, 0xcd676af6, 0xe8f5471e),
    (0x4c8, 0xfa0f3db5, 0x4e4c6a04),
    (0x4cc, 0x949a6d1e, 0x9016bdb5),
    (0x4d0, 0x0f986bb4, 0x9e79b35c),
    (0x4d4, 0x78f76acc, 0xf3ad0f6f),
    (0x4d8, 0x893e9ed3, 0x3591e44e),
    (0x4dc, 0xc43d3b9f, 0x0026e7f8),
    (0x4f0, 0xd1ccb6de, 0x133ddf31),
    (0x4f4, 0x21ea1218, 0x00000000),
    (0x4f8, 0x328dc9f4, 0xcb87dff1),
    (0x4fc, 0x29cb2e71, 0xa16c8c72),
    (0x500, 0xc527c1e7, 0xdbb50da8),
    (0x508, 0x32acbb73, 0x0406ae28),
    (0x50c, 0x053f8e3b, 0x64b67320),
    (0x510, 0x1e97cf85, 0xf45efb84),
    (0x514, 0x79fb2767, 0xbed60833),
    (0x518, 0x2aa5adda, 0xee794b6c),
    (0x51c, 0xf77d32f9, 0x75f80ed6),
    (0x520, 0x8df88222, 0x4cad0abe),
    (0x524, 0xb95fc799, 0x3a79f82a),
    (0x578, 0x4d021b51, 0x17ff61df),
    (0x584, 0x601b87d8, 0x58c6a7b7),
    (0x588, 0x1501c237, 0x00000000),
    (0x58c, 0x24e6fd43, 0x00000000),
    (0x594, 0x0bf61c5c, 0xc4631129),
    (0x598, 0x75c70485, 0xd1968c6c),
    (0x59c, 0xe0b5f504, 0xaa793d00),
    (0x5a0, 0xe79c3f8f, 0x9d5c3548),
    (0x5a4, 0x2282abf1, 0xaf06fc15),
    (0x5a8, 0xe0fd16f8, 0x29c39892),
    (0x5ac, 0x73c258a0, 0xb5203db4),
    (0x5b4, 0x9fc86f40, 0xd8227d6b),
    (0x5bc, 0x9c47ea42, 0x6abac474),
    (0x5c0, 0x0a002f12, 0xdb358169),
    (0x5c8, 0xba2b2657, 0xffeb863e),
    (0x5cc, 0xa1783cb0, 0x24682e0b),
    (0x5d4, 0x479c9364, 0x4cc0bc67),
    (0x5e0, 0xaadb87cf, 0x06127053),
    (0x5e4, 0x8a446cc3, 0xd68324f2),
    (0x5ec, 0x0bd3a384, 0x70a9f115),
    (0x5fc, 0x24cb1f6c, 0x4d14a412),
    (0x600, 0x3df56743, 0xcf769761),
    (0x604, 0xd5c4a187, 0xa7f09a54),
    (0x608, 0x4b91c0f1, 0x0e57fd01),
    (0x60c, 0xca83aa05, 0x8956da84),
    (0x614, 0xac7dca88, 0x7444526c),
    (0x618, 0x978155a1, 0x8d01bf56),
    (0x644, 0xff7f05de, 0xd56256b3),
    (0x648, 0x51b058b3, 0x18ec72d6),
    (0x65c, 0x43998925, 0xd06f3e3c),
    (0x664, 0xfb0e70c2, 0x690e11f7),
    // Items whose label component the dump did not read (measured on the page).
    (0x56c, 0xd6ce6581, 0xbe0d49f4),
    (0x590, 0x7eb728dd, 0x00000000),
    (0x5e8, 0xdaf15de8, 0x7be69fcf),
    (0x5f8, 0x5e402366, 0xd51762c0),
    // One-byte switches at odd offsets (the watch skips them): `+0x591` by its
    // key, joaat("rtDynamicShadows"); `+0x5a9` [I] by its place among the
    // shadow items (between soft and long shadows).
    (0x591, 0x8ef0e277, 0x29d864b7),
    (0x5a9, 0x6834d987, 0x41f72f8c),
];

/// The rows whose item has no label component, by their item's component
/// getter (RVA): (getter, block field). They get keys of ours
/// (`name_unlabelled`).
const UNLABELLED_ROWS: [(usize, usize); 7] = [
    (0x05ef_e7d0, 0x564),
    (0x05ef_e7a0, 0x568),
    (0x05ef_e770, 0x57c),
    (0x05ef_e740, 0x580),
    (0x05ef_e700, 0x5d0),
    (0x05ef_e6d0, 0x5f0),
    (0x05ef_e6a0, 0x5f4),
];

/// Our label and description keys of a row without them (`name_unlabelled`).
fn own_label_key(field: usize) -> u32 {
    joaat(&format!("LARP_GFX_LABEL_{field:X}"))
}
fn own_desc_key(field: usize) -> u32 {
    joaat(&format!("LARP_GFX_DESC_{field:X}"))
}

/// The words of a page key from the static tables: a row's label or
/// description key (`PAGE_ROWS`), or our key of a row without one.
fn page_text(key: u32) -> Option<Text> {
    static OURS: LazyLock<HashMap<u32, (usize, bool)>> = LazyLock::new(|| {
        let fields = PAGE_ROWS.iter().map(|r| r.0).chain(UNLABELLED_ROWS.iter().map(|r| r.1));
        fields.flat_map(|f| [(own_label_key(f), (f, true)), (own_desc_key(f), (f, false))]).collect()
    });
    if let Some(row) = PAGE_ROWS.iter().find(|r| r.1 == key) {
        return label_for(Some(key), Some(row.0));
    }
    if let Some(row) = PAGE_ROWS.iter().find(|r| r.2 == key && key != 0) {
        return about_for(Some(row.0));
    }
    match OURS.get(&key) {
        Some(&(field, true)) => label_for(None, Some(field)),
        Some(&(field, false)) => about_for(Some(field)),
        None => None,
    }
}

// BEGIN FIELD_TEXTS
/// Rows whose label key is not one of `OWN_ROW_TEXTS`, by settings block
/// field: (field, English, Portuguese, English description, Portuguese
/// description). The title has no words for them: ours, short, saying only
/// what the setting does. (`+0x4a4`, `fsrQuality`, `GFX_FSR`, and `+0x510`,
/// `fsrSharpen`, are RDR2's `fsr2Index` and `fsr2Sharpen` under other keys;
/// the words are ours too.)
const FIELD_TEXTS: [(usize, &str, &str, &str, &str); 7] = [
    // Ours (`GFX_DESIRED_FPS`).
    (0x49c, "Desired Frame Rate", "Taxa de quadros desejada",
        "Select the frame rate the game should aim for.",
        "Selecione a taxa de quadros que o jogo deve buscar."),
    // Ours (`GFX_FSR`).
    (0x4a4, "AMD FSR", "AMD FSR",
        "The mode of AMD FSR upscaling, from anti-aliasing at native resolution to the fastest performance mode.",
        "O modo do upscaling AMD FSR, da suavização na resolução nativa ao modo de desempenho mais rápido."),
    // Ours (`GFX_GLOBAL_ILLUMINATION_QUALITY`; RDR2's "Global Illumination
    // Quality" is `ambientLightingQuality`, the `+0x494` row).
    (0x4a8, "Global Illumination", "Iluminação global",
        "Adjusts the quality of indirect light bounced off surfaces.",
        "Ajuste a qualidade da luz indireta refletida pelas superfícies."),
    // Ours (`GFX_HAIR_QUALITY`).
    (0x4b0, "Hair Quality", "Qualidade do cabelo",
        "Adjusts the quality of hair rendering on characters.",
        "Ajuste a qualidade da renderização do cabelo dos personagens."),
    // Ours (`fsrSharpen`).
    (0x510, "AMD FSR Sharpening", "Nitidez do AMD FSR",
        "Strength of the sharpening FSR applies to the upscaled picture.",
        "Intensidade da nitidez que o FSR aplica à imagem ampliada."),
    // Ours (member `0xdcfd7006`, between `ssroSampleCount` and
    // `terrainShadowQuality`: its name was not found).
    (0x5bc, "Advanced Quality", "Qualidade avançada",
        "Adjusts one of the advanced graphics quality levels.",
        "Ajuste um dos níveis de qualidade dos gráficos avançados."),
    // Ours (`terrainShadowQuality`, in RDR2's data but not on its page).
    (0x5c0, "Terrain Shadow Quality", "Qualidade das sombras do terreno",
        "Adjusts the quality of shadows cast by the terrain.",
        "Ajuste a qualidade das sombras projetadas pelo terreno."),
];
// END FIELD_TEXTS

/// The order of the rows in their sections, as RDR2's Graphics page has
/// them (settings block fields; rows not listed follow, in the title's order).
const ORDER: [usize; 46] = [
    // Graphics: preset, frame rate and upscaler first, then RDR2's list.
    0x4ac, 0x49c, 0x4a4, 0x4d4, 0x498, 0x4b4, 0x4a8, 0x4a0, 0x4b8, 0x494, 0x4c4, 0x4bc, 0x4dc, 0x4d8, 0x4c0, 0x4d0,
    0x4b0, 0x4c8, 0x4cc,
    // Advanced graphics: RDR2's advanced list where the title has the field.
    0x5e4, 0x598, 0x5e0, 0x5e8, 0x578, 0x5ac, 0x5a4, 0x5a8, 0x5fc, 0x604, 0x594, 0x5b4, 0x56c, 0x524, 0x518, 0x5c8,
    0x584, 0x500, 0x514, 0x5cc, 0x4f0, 0x5c4, 0x4fc, 0x564, 0x5f8, 0x5ec, 0x508,
];

fn known(label: Option<u32>) -> Option<&'static Known> {
    let label = label?;
    KNOWN.iter().find(|k| k.label == label)
}

fn label_text(label: Option<u32>) -> String {
    match (known(label), label) {
        (Some(k), _) => k.name.to_owned(),
        (None, Some(l)) => format!("label {l:#010x}"),
        (None, None) => "no label".to_owned(),
    }
}

// ---------------------------------------------------------------------------
// The title's functions and their code in build 1.0.2.1.
// ---------------------------------------------------------------------------

/// `0x23a5590(provider)`: registers the settings tabs.
const REGISTER_ALL: usize = 0x023a_5590;
const REGISTER_ALL_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x58];
/// The whole function, `0x23a5590..0x23a570b` (no `gs:[0x58]` in it).
const REGISTER_ALL_CODE: [u8; 0x17b] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x48, 0x89, 0xce, 0x48, 0x81, 0xc1, 0xd8, 0x0e, 0x00, 0x00,
    0xe8, 0x1b, 0x4a, 0x5f, 0x03, 0xe8, 0x96, 0x24, 0x3e, 0xfe, 0x48, 0x8d, 0x54, 0x24, 0x54, 0x4c,
    0x8d, 0x8e, 0x00, 0x0e, 0x00, 0x00, 0x48, 0x8d, 0x8e, 0x6c, 0x1b, 0x00, 0x00, 0x49, 0x89, 0xc0,
    0xc7, 0x02, 0x65, 0xda, 0x65, 0xb5, 0x48, 0x89, 0x54, 0x24, 0x20, 0xba, 0xff, 0xff, 0xff, 0xff,
    0xe8, 0x8b, 0x55, 0xfe, 0xfd, 0x48, 0x8d, 0x54, 0x24, 0x50, 0x48, 0x89, 0xf1, 0x41, 0xb8, 0x0d,
    0x3a, 0x68, 0x23, 0x41, 0xb9, 0x53, 0x91, 0xe1, 0x67, 0xc7, 0x44, 0x24, 0x20, 0x0d, 0x3a, 0x68,
    0x23, 0xc7, 0x02, 0xdf, 0x3a, 0x24, 0x1b, 0xe8, 0x94, 0x01, 0x00, 0x00, 0x48, 0x8d, 0x54, 0x24,
    0x4c, 0xbf, 0xd5, 0x46, 0xdf, 0xe4, 0x48, 0x89, 0xf1, 0x41, 0xb8, 0x56, 0xc9, 0x6f, 0xf0, 0x41,
    0xb9, 0xb3, 0x8d, 0x16, 0x35, 0xc7, 0x02, 0x49, 0x6c, 0x55, 0x85, 0x89, 0x7c, 0x24, 0x20, 0xe8,
    0x6c, 0x01, 0x00, 0x00, 0x48, 0x8d, 0x54, 0x24, 0x48, 0x48, 0x89, 0xf1, 0x41, 0xb8, 0x4b, 0xe6,
    0x23, 0x17, 0x41, 0xb9, 0x9f, 0x2d, 0x4b, 0x61, 0x89, 0x7c, 0x24, 0x20, 0xc7, 0x02, 0x66, 0xc5,
    0x09, 0xbd, 0xe8, 0x49, 0x01, 0x00, 0x00, 0x48, 0x8d, 0x54, 0x24, 0x44, 0x48, 0x89, 0xf1, 0x41,
    0xb8, 0x47, 0x2a, 0xd8, 0x17, 0x41, 0xb9, 0x17, 0xa7, 0x99, 0xc3, 0x89, 0x7c, 0x24, 0x20, 0xc7,
    0x02, 0xf1, 0x18, 0xb1, 0x8c, 0xe8, 0x26, 0x01, 0x00, 0x00, 0x48, 0x8d, 0x54, 0x24, 0x40, 0x48,
    0x89, 0xf1, 0x41, 0xb8, 0xdb, 0x32, 0x2d, 0x1b, 0x41, 0xb9, 0xa3, 0xec, 0x61, 0xbf, 0x89, 0x7c,
    0x24, 0x20, 0xc7, 0x02, 0x0b, 0xe4, 0xfa, 0xe1, 0xe8, 0x03, 0x01, 0x00, 0x00, 0x48, 0x8d, 0x54,
    0x24, 0x3c, 0x48, 0x89, 0xf1, 0x41, 0xb8, 0xb6, 0x4d, 0x58, 0x25, 0x41, 0xb9, 0x61, 0x35, 0xe8,
    0x41, 0x89, 0x7c, 0x24, 0x20, 0xc7, 0x02, 0x41, 0x18, 0xa8, 0xb2, 0xe8, 0xe0, 0x00, 0x00, 0x00,
    0x48, 0x8d, 0x54, 0x24, 0x38, 0x48, 0x89, 0xf1, 0x41, 0xb8, 0xe8, 0x6a, 0x0c, 0xb8, 0x41, 0xb9,
    0x0d, 0xa5, 0x40, 0x4f, 0x89, 0x7c, 0x24, 0x20, 0xc7, 0x02, 0xff, 0x13, 0x66, 0xb8, 0xe8, 0xbd,
    0x00, 0x00, 0x00, 0xe8, 0x68, 0x97, 0xe6, 0xff, 0x84, 0xc0, 0x75, 0x27, 0x48, 0x8d, 0x54, 0x24,
    0x34, 0x48, 0x89, 0xf1, 0x41, 0xb8, 0xb3, 0x24, 0x18, 0x36, 0x41, 0xb9, 0xb8, 0xbc, 0xbb, 0x0b,
    0xc7, 0x44, 0x24, 0x20, 0xb3, 0x24, 0x18, 0x36, 0xc7, 0x02, 0x05, 0xd5, 0x26, 0x59, 0xe8, 0x8d,
    0x00, 0x00, 0x00, 0x90, 0x48, 0x83, 0xc4, 0x58, 0x5f, 0x5e, 0xc3,
];

/// `0x23a5790(provider, &id, name, text, style)`: registers one tab.
const REGISTER_ONE: usize = 0x023a_5790;
const REGISTER_ONE_PROLOGUE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54];
/// The whole function, `0x23a5790..0x23a582f`.
const REGISTER_ONE_CODE: [u8; 0x9f] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x40, 0x48, 0x8b,
    0x81, 0xd8, 0x0e, 0x00, 0x00, 0x44, 0x8b, 0xa4, 0x24, 0xa0, 0x00, 0x00, 0x00, 0x48, 0x8d, 0xb9,
    0xd8, 0x0e, 0x00, 0x00, 0x49, 0x89, 0xcf, 0x44, 0x89, 0xce, 0x44, 0x89, 0xc3, 0x49, 0x89, 0xd6,
    0x48, 0x89, 0xf9, 0xff, 0x50, 0x78, 0x45, 0x8b, 0xbf, 0x6c, 0x1b, 0x00, 0x00, 0xb9, 0x48, 0x00,
    0x00, 0x00, 0x89, 0xc5, 0xe8, 0x57, 0x19, 0xbf, 0x02, 0x48, 0x85, 0xc0, 0x74, 0x41, 0x41, 0x8b,
    0x0e, 0x48, 0x8d, 0x54, 0x24, 0x3c, 0x41, 0x89, 0xf1, 0x41, 0x39, 0xef, 0x41, 0x89, 0xd8, 0x48,
    0x89, 0xc6, 0x89, 0x0a, 0x48, 0x89, 0xc1, 0x0f, 0x94, 0x44, 0x24, 0x28, 0x44, 0x89, 0x64, 0x24,
    0x20, 0xe8, 0x2a, 0x00, 0x00, 0x00, 0x48, 0x89, 0xf9, 0x48, 0x89, 0xf2, 0x48, 0x83, 0xc4, 0x40,
    0x5b, 0x5d, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5e, 0x41, 0x5f, 0xe9, 0xb1, 0x45, 0x77, 0xff, 0x90,
    0x48, 0x83, 0xc4, 0x40, 0x5b, 0x5d, 0x5f, 0x5e, 0x41, 0x5c, 0x41, 0x5e, 0x41, 0x5f, 0xc3,
];

/// `0x239d470(list, &category)`: builds a tab's list.
const BUILD_LIST: usize = 0x0239_d470;
const BUILD_LIST_PROLOGUE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
const BUILD_LIST_CODE: [u8; 0x13] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0xb8,
    0x01, 0x00, 0x00,
];
/// Its `lea r9, [rip + 0x8b8]` of the filter (`0x239d5f1`).
const BUILD_LIST_FILTER_REF: usize = 0x0239_d5f1;
const BUILD_LIST_FILTER_REF_CODE: [u8; 7] = [0x4c, 0x8d, 0x0d, 0xb8, 0x08, 0x00, 0x00];

/// `0x239deb0(walk, node)`: the list's filter (`walk + 0x10` = the tab's id).
const FILTER: usize = 0x0239_deb0;
const FILTER_PROLOGUE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
const FILTER_CODE: [u8; 0x10] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x38,
];
/// Its reads of the section (`0x98d5374`) and category (`0x98d5380`) type ids.
const FILTER_SECTION_REF: usize = 0x0239_deed;
const FILTER_CATEGORY_REF: usize = 0x0239_df58;
const FILTER_SECTION_REF_CODE: [u8; 12] = [0x8b, 0x15, 0x81, 0x74, 0x53, 0x07, 0x48, 0x8b, 0x01, 0xff, 0x50, 0x08];
const FILTER_CATEGORY_REF_CODE: [u8; 12] = [0x8b, 0x15, 0x22, 0x74, 0x53, 0x07, 0x48, 0x8b, 0x01, 0xff, 0x50, 0x08];

/// `0x231f950(binding) -> bool`: the 1st term of a row's `CanRestoreDefault`.
const NOT_DISABLED: usize = 0x0231_f950;
const NOT_DISABLED_PROLOGUE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20];
/// `0x231f950..0x231f968`, then `0x231f971..0x231f9c3`: the 9 bytes between
/// (`mov rdx, gs:[0x58]`) are rewritten by the loader and not compared.
const NOT_DISABLED_CODE: [u8; 0x18] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x39, 0x40, 0xb6, 0x01, 0x48, 0x85, 0xff,
    0x74, 0x57, 0x8b, 0x05, 0xc4, 0x91, 0xae, 0x04,
];
const NOT_DISABLED_TAIL: usize = 0x0231_f971;
const NOT_DISABLED_TAIL_CODE: [u8; 0x52] = [
    0x48, 0x8b, 0x04, 0xc2, 0x80, 0xb8, 0x08, 0x00, 0x00, 0x00, 0x00, 0x75, 0x0b, 0x48, 0x89, 0xcb,
    0xe8, 0x0e, 0xc0, 0x2b, 0x03, 0x48, 0x89, 0xd9, 0x48, 0x8b, 0x47, 0x08, 0xf6, 0x40, 0x1e, 0x04,
    0x75, 0x24, 0x48, 0x8b, 0x01, 0x48, 0x8b, 0x40, 0x08, 0x48, 0x8b, 0x08, 0x48, 0x85, 0xc9, 0x74,
    0x17, 0x8b, 0x15, 0xc0, 0x59, 0x5b, 0x07, 0x48, 0x8b, 0x01, 0xff, 0x50, 0x08, 0x48, 0x85, 0xc0,
    0x40, 0x0f, 0x94, 0xc6, 0xeb, 0x02, 0x31, 0xf6, 0x89, 0xf0, 0x48, 0x83, 0xc4, 0x20, 0x5b, 0x5f,
    0x5e, 0xc3,
];

/// `0x231fdd0(binding) -> bool`: the 2nd term ("at its default"; `CanRestoreDefault` needs it 0).
const LOCKED: usize = 0x0231_fdd0;
const LOCKED_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x58];
const LOCKED_CODE: [u8; 0x59] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x58, 0x4c, 0x8d, 0x44, 0x24, 0x27, 0x48, 0x89, 0xce, 0x41, 0xc6,
    0x00, 0x00, 0x48, 0x8b, 0x11, 0x48, 0x8b, 0x49, 0x10, 0xe8, 0xf2, 0xd8, 0x43, 0x01, 0x84, 0xc0,
    0x74, 0x06, 0x8a, 0x44, 0x24, 0x27, 0xeb, 0x28, 0x48, 0x8d, 0x7c, 0x24, 0x28, 0x48, 0x89, 0xf9,
    0xe8, 0x0b, 0xea, 0x04, 0xfe, 0x48, 0x8d, 0x05, 0x84, 0x0a, 0x28, 0x04, 0x48, 0x89, 0xf1, 0x48,
    0x89, 0xfa, 0x48, 0x89, 0x07, 0x66, 0xc7, 0x47, 0x28, 0x01, 0x00, 0xe8, 0xb0, 0xfb, 0xff, 0xff,
    0x24, 0x01, 0x48, 0x83, 0xc4, 0x58, 0x5f, 0x5e, 0xc3,
];

/// `0x23a3870`: both terms called with `&row + 0x40` (`lea rbx, [rcx + 0x40]`).
const ENABLED_CALLER: usize = 0x023a_3878;
const ENABLED_CALLER_CODE: [u8; 0x1c] = [
    0x48, 0x8d, 0x59, 0x40, 0x48, 0x89, 0xcf, 0x48, 0x89, 0xd6, 0x48, 0x89, 0xd9, 0xe8, 0xc6, 0xc0,
    0xf7, 0xff, 0x48, 0x89, 0xd9, 0x89, 0xc5, 0xe8, 0x3c, 0xc5, 0xf7, 0xff,
];
/// The reads of the label (`0x23a4e42`), integer min (`0x23a358a`) and max
/// (`0x23a35cf`) type ids.
const LABEL_REF: usize = 0x023a_4e42;
const LABEL_REF_CODE: [u8; 6] = [0x8b, 0x15, 0x00, 0x05, 0x53, 0x07];
const INT_MIN_REF: usize = 0x023a_358a;
const INT_MIN_REF_CODE: [u8; 6] = [0x8b, 0x15, 0x28, 0x15, 0x53, 0x07];
const INT_MAX_REF: usize = 0x023a_35cf;
const INT_MAX_REF_CODE: [u8; 6] = [0x8b, 0x15, 0xe7, 0x14, 0x53, 0x07];

/// `0x37580d0(&db, key, raw, &found db) -> entry`: the text databases'
/// lookup (an invalid `db` = every loaded database, newest first; `0` when
/// none has the key). The text objects resolve their key through it
/// (`0xc3f5d0`, `0x375d28c`).
const TEXT_LOOKUP: usize = 0x0375_80d0;
const TEXT_LOOKUP_PROLOGUE: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
const TEXT_LOOKUP_CODE: [u8; 0x3b] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x78,
    0xc5, 0xf9, 0x7f, 0x74, 0x24, 0x60, 0x4c, 0x89, 0xce, 0x44, 0x89, 0xc5, 0x89, 0xd3, 0x48, 0x89,
    0xcf, 0x4d, 0x85, 0xc9, 0x74, 0x08, 0x48, 0x89, 0xf1, 0xe8, 0xb2, 0xb0, 0x25, 0xfd, 0x44, 0x8b,
    0x37, 0x44, 0x8b, 0x7f, 0x04, 0x44, 0x89, 0xf1, 0x44, 0x89, 0xfa,
];
/// `0xc3f5d0`'s call of it (`r8d` = 0, `r9` = the text object's database).
const TEXT_LOOKUP_CALLER: usize = 0x00c3_f5f0;
const TEXT_LOOKUP_CALLER_CODE: [u8; 0x10] = [
    0x48, 0x89, 0xd9, 0x89, 0xfa, 0x45, 0x31, 0xc0, 0x49, 0x89, 0xf1, 0xe8, 0xd0, 0x8a, 0xb1, 0x02,
];
/// A key every language's `Settings` database has (`Display`, the Display
/// tab): its entry gives the class of the title's text entries (16 bytes:
/// vtable, `char* Text` at +8, parser structure `0xa8478889`).
const PROBE_TEXT_KEY: u32 = 0xc399_a717;

/// `0x23a4e10(row)`: fills a row from its static item (label `+0x1c`,
/// description `+0x20`, `CanRestoreDefault` `+0x3a`, row type `+0x34`, converter `+0x58`).
const ROW_INIT: usize = 0x023a_4e10;
const ROW_INIT_PROLOGUE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20];
const ROW_INIT_CODE: [u8; 0x30] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x41, 0x40, 0x48, 0x89, 0xce, 0x48, 0x8d,
    0x79, 0x40, 0x48, 0x85, 0xc0, 0x74, 0x09, 0x48, 0x8b, 0x40, 0x08, 0x48, 0x8b, 0x08, 0xeb, 0x0d,
    0x48, 0x8b, 0x46, 0x48, 0x48, 0x85, 0xc0, 0x74, 0x1f, 0x48, 0x8b, 0x48, 0x10, 0x48, 0x85, 0xc9,
];
/// Its read of the description type id (`0x98d534c`).
const DESC_REF: usize = 0x023a_4e7b;
const DESC_REF_CODE: [u8; 6] = [0x8b, 0x15, 0xcb, 0x04, 0x53, 0x07];

/// `0x23ad150(provider)`: the screen opens on the first tab (`0x22cd730`
/// sets `+0x1b6c`, the current tab's index, then `0x239d1b0` builds it).
const SELECT_FIRST: usize = 0x023a_d150;
const SELECT_FIRST_PROLOGUE: [u8; 6] = [0x56, 0x57, 0x48, 0x83, 0xec, 0x28];
const SELECT_FIRST_CODE: [u8; 0x62] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x8b, 0x81, 0xd8, 0x0e, 0x00, 0x00, 0x48, 0x8d, 0xb9,
    0xd8, 0x0e, 0x00, 0x00, 0x48, 0x89, 0xce, 0x48, 0x89, 0xf9, 0xff, 0x50, 0x78, 0x85, 0xc0, 0x74,
    0x39, 0x48, 0x8b, 0x86, 0xd8, 0x0e, 0x00, 0x00, 0x48, 0x89, 0xf9, 0xff, 0x50, 0x78, 0x48, 0x8b,
    0x86, 0xf8, 0x0e, 0x00, 0x00, 0x48, 0x83, 0x38, 0x00, 0x74, 0x1f, 0x48, 0x8d, 0x8e, 0x6c, 0x1b,
    0x00, 0x00, 0x31, 0xd2, 0x45, 0x31, 0xc0, 0xe8, 0x94, 0x05, 0xf2, 0xff, 0x48, 0x89, 0xf1, 0x48,
    0x83, 0xc4, 0x28, 0x5f, 0x5e, 0xe9, 0x06, 0x00, 0xff, 0xff, 0x90, 0x48, 0x83, 0xc4, 0x28, 0x5f,
    0x5e, 0xc3,
];
const SET_TAB_INDEX: usize = 0x022c_d730;
const SET_TAB_INDEX_CODE: [u8; 0x10] = [
    0x45, 0x89, 0xc1, 0x4c, 0x8b, 0x05, 0x6e, 0x76, 0xb5, 0x07, 0x4d, 0x85, 0xc0, 0x0f, 0x85, 0x0d,
];
const BUILD_TAB: usize = 0x0239_d1b0;
const BUILD_TAB_CODE: [u8; 0x10] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0x08,
];
/// The provider's tab list: the list object (`vt+0x78` = count), its
/// pointers, the current tab's index; a tab's id at `+0x30`.
const TABS: usize = 0xed8;
const TABS_DATA: usize = 0xef8;
const TAB_INDEX: usize = 0x1b6c;
const TAB_ID: usize = 0x30;

/// `0x239e0a0(list, &count)`: after the walk (its only caller, `0x239d5f1`
/// + 0x40), sorts the sections (`list+0x218` capacity, `+0x21c` count,
/// `+0x220` entries of 0x20 bytes: `{capacity, count, rows*, section id,
/// order}`) and counts the rows the list will show.
const SECTIONS: usize = 0x0239_e0a0;
const SECTIONS_PROLOGUE: [u8; 9] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28];
const SECTIONS_CODE: [u8; 0x20] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xcf, 0x48, 0x8b, 0x89, 0x20,
    0x02, 0x00, 0x00, 0x48, 0x89, 0xd6, 0x44, 0x8b, 0x87, 0x1c, 0x02, 0x00, 0x00, 0x4c, 0x89, 0xc2,
];
const SECTIONS_CALL: usize = 0x0239_d631;
const SECTIONS_CALL_CODE: [u8; 5] = [0xe8, 0x6a, 0x0a, 0x00, 0x00];

/// `0x23a1050(&{node, parent, value}) -> row`: the row factory (the class by
/// the node's type; the constructor copies the binding and fills the row).
/// Compared from +7 (`ROW_MAKE_CODE` is the code after the 7-byte prologue).
const ROW_MAKE: usize = 0x023a_1050;
const ROW_MAKE_CODE: [u8; 0x14] = [
    0x48, 0x8b, 0x01, 0x48, 0x89, 0xce, 0x48, 0x85, 0xc0, 0x74, 0x09, 0x48, 0x8b, 0x40, 0x08, 0x48, 0x8b, 0x08, 0xeb, 0x11,
];
/// The filter's use of it: factory, `vt+0x38`, `vt+0x40`, then the row goes
/// into its section's array (grown by `0x22be480` when full).
const ROW_MAKE_CALL: usize = 0x0239_dff8;
const ROW_MAKE_CALL_CODE: [u8; 0x20] = [
    0x8b, 0x43, 0x10, 0x48, 0x89, 0x41, 0x10, 0xe8, 0x4c, 0x30, 0x00, 0x00, 0x48, 0x85, 0xc0, 0x74, 0x4c, 0x48, 0x89, 0xc3,
    0x48, 0x8b, 0x00, 0x48, 0x89, 0xd9, 0xff, 0x50, 0x38, 0x48, 0x8b, 0x03,
];
const GROW: usize = 0x022b_e480;
const GROW_CODE: [u8; 0x10] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x4c, 0x8d, 0x74, 0x24, 0x20, 0x89, 0xd3,
];

/// The settings block's parts the page's rows are bound into (a copy of
/// the whole block: graphics at +0x460, advanced graphics at +0x4E0).
const GRAPHICS_PART: usize = 0x460;
const GRAPHICS_PART_SIZE: usize = 0x80;

/// The component type ids (counters the title fills at start).
const TYPE_CATEGORY: usize = 0x098d_5380;
const TYPE_SECTION: usize = 0x098d_5374;
const TYPE_LABEL: usize = 0x098d_5348;
const TYPE_DESC: usize = 0x098d_534c;
const TYPE_DISABLED: usize = 0x098d_5368;
const TYPE_INT_MIN: usize = 0x098d_4ab8;
const TYPE_INT_MAX: usize = 0x098d_4abc;

// ---------------------------------------------------------------------------
// Switches and state.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Off,
    /// G0 and the G3 measurement only.
    Log,
    /// G0..G3.
    On,
}

static MODE: LazyLock<Mode> = LazyLock::new(|| match std::env::var("LARP_GRAPHICS_MENU") {
    Ok(v) if v.trim() == "1" => Mode::On,
    Ok(v) if v.trim().eq_ignore_ascii_case("log") => Mode::Log,
    _ => Mode::Off,
});

fn sub_switch(var: &str) -> bool {
    *MODE == Mode::On && std::env::var(var).map_or(true, |v| v.trim() != "0")
}
static TAB: LazyLock<bool> = LazyLock::new(|| sub_switch("LARP_GRAPHICS_MENU_TAB"));
/// G2, off by default (`LARP_GRAPHICS_MENU_ENABLE=1` turns it on, only to
/// measure): the two terms `0x231f950`/`0x231fdd0` feed the row's
/// `CanRestoreDefault` (`+0x3a`, property `0x654f7df1`), not its `Enabled`.
/// `Enabled` (`+0x39`, `0x769b5cd3`) comes from the row's state `+0x38`
/// that `0x23a36d0` computes from the item's condition component
/// (`0x98cbba0`, `{id1, want1, id2, want2}` asked of the settings manager's
/// `vt+0xf8` = `0x2243190`): the title's own dependencies (FSR and sharpening
/// on TAA `0x17`/`0x15`, see-through shadows `0x1e`...), already native.
/// Forcing the terms offered "restore default" on rows the title marks as
/// not restorable (`0x98d5368`).
static ENABLE: LazyLock<bool> = LazyLock::new(|| {
    *MODE == Mode::On && std::env::var("LARP_GRAPHICS_MENU_ENABLE").is_ok_and(|v| v.trim() == "1")
});
static BRIDGE: LazyLock<bool> = LazyLock::new(|| sub_switch("LARP_GRAPHICS_MENU_BRIDGE"));
/// The tab goes first (else last).
static FIRST: LazyLock<bool> = LazyLock::new(|| sub_switch("LARP_GRAPHICS_MENU_FIRST"));
/// The screen still opens on the title's first tab (Controls) with the
/// Graphics tab first; `LARP_GRAPHICS_MENU_START=graphics` opens on it.
static START_GRAPHICS: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("LARP_GRAPHICS_MENU_START").is_ok_and(|v| v.trim().eq_ignore_ascii_case("graphics"))
});
/// The page's missing texts are given (`log` mode only logs them).
static TEXT: LazyLock<bool> = LazyLock::new(|| sub_switch("LARP_GRAPHICS_MENU_TEXT"));
/// G2 restart lock (on with the page; `LARP_GRAPHICS_MENU_RESTART_LOCK=0`
/// leaves it out): while the game is in play (`larp_gpu::frame_reset`), a
/// row bound to a field of the title's restart list (`crate::framereset`,
/// read from its compare `0x22448c0`) is shown disabled, as the title shows
/// a row whose condition fails (`row + 0x38` = 1, published as `Enabled` by
/// `0x23a3870`), with our tip (`row + 0x28`, [`LOCK_TIP`]) saying why. A
/// change of such a field makes the title's set ask for its frame reset,
/// which frees in play what the next frame still uses (the crashes of 07/12,
/// `RE\ui\crash-graficos-sair-analise.md`). Before the story loads the rows
/// stay free.
static RESTART_LOCK: LazyLock<bool> = LazyLock::new(|| sub_switch("LARP_GRAPHICS_MENU_RESTART_LOCK"));
/// The lock is in: the list was read and the row state is hooked (here or
/// by `crate::mousesens`).
static LOCK_LIVE: AtomicBool = AtomicBool::new(false);
/// The tip of a locked row: a key of ours (no database has it), its words
/// the layer's `menu.graphics.restart_locked` in the layer's language.
const LOCK_TIP: u32 = joaat("LARP_GFX_RESTART_LOCKED");
/// A row's tip (`0x98d5440`, shown for a disabled row) and state (0 shown,
/// 1 disabled, 2 hidden; `crate::mousesens`).
const ROW_TIP: usize = 0x28;
const ROW_STATE_AT: usize = 0x38;
static ORIGINAL_ROW_STATE: AtomicUsize = AtomicUsize::new(0);

static BASE: AtomicUsize = AtomicUsize::new(0);
/// The hooks are in (the module's other entry points do nothing before).
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ORIGINAL_REGISTER_ALL: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_REGISTER_ONE: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_BUILD_LIST: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_FILTER: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_NOT_DISABLED: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_LOCKED: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_TEXT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_ROW_INIT: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_SELECT_FIRST: AtomicUsize = AtomicUsize::new(0);
static ORIGINAL_SECTIONS: AtomicUsize = AtomicUsize::new(0);
/// The rows are put in RDR2's order (`LARP_GRAPHICS_MENU_ORDER=0`: the title's).
static ORDER_ON: LazyLock<bool> = LazyLock::new(|| sub_switch("LARP_GRAPHICS_MENU_ORDER"));

/// The class of the title's text entries (learnt from a found entry), and
/// the entries made for the page's keys (`{vtable, char*}`, kept for good).
static ENTRY_VTABLE: AtomicUsize = AtomicUsize::new(0);
static ENTRIES: LazyLock<Mutex<HashMap<(u32, String), usize>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// The text lookup's hook is in (the common text service).
static TEXT_SERVICE: AtomicBool = AtomicBool::new(false);
/// What each of the page's text keys says (row labels and descriptions,
/// learnt from the rows' block fields).
static TEXTS: LazyLock<Mutex<HashMap<u32, Text>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static MISSING_SAID: AtomicU64 = AtomicU64::new(0);
/// The block copy the page's rows are bound into (0: not seen yet).
static BLOCK_COPY: AtomicUsize = AtomicUsize::new(0);
static ROWS_SAID: AtomicU64 = AtomicU64::new(0);

/// The tab whose list was built last (0: none yet).
static LIST_CATEGORY: AtomicU32 = AtomicU32::new(0);
static OPENINGS: AtomicU64 = AtomicU64::new(0);
static BUILDS: AtomicU64 = AtomicU64::new(0);

/// The settings manager and its current block's offset (`crate::settings`).
static MANAGER: AtomicUsize = AtomicUsize::new(0);
static CURRENT_AT: AtomicUsize = AtomicUsize::new(usize::MAX);
static FRAMES: AtomicU64 = AtomicU64::new(0);
static APPLIES: AtomicU64 = AtomicU64::new(0);

/// Lines said once (node details, CanRestoreDefault answers, watches).
static SAID: LazyLock<Mutex<HashSet<(u8, usize, u64)>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
/// The last summary of a list build, per tab.
static LAST_SUMMARY: LazyLock<Mutex<HashMap<u32, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// The values watched (G3).
static WATCH: Mutex<Vec<Watched>> = Mutex::new(Vec::new());
static WATCHING: AtomicBool = AtomicBool::new(false);
/// The block the title applied last (G3).
static LAST_BLOCK: Mutex<Option<Vec<u8>>> = Mutex::new(None);

thread_local! {
    /// The tabs `0x23a5790` registered inside the current `0x23a5590`.
    static REGISTERED: RefCell<Option<Vec<(u32, u32, u32, u32)>>> = const { RefCell::new(None) };
    /// The list build in progress on this thread.
    static WALK: RefCell<Option<Walk>> = const { RefCell::new(None) };
}

fn say_once(kind: u8, a: usize, b: u64) -> bool {
    SAID.lock().unwrap_or_else(|e| e.into_inner()).insert((kind, a, b))
}

/// Counts of one list build (G0).
struct Walk {
    tab: u32,
    nodes: u32,
    /// Nodes without a category component (they take their section's verdict).
    plain: u32,
    plain_disabled_mark: u32,
    /// Per category id: (nodes, kept by the filter, with the disabled mark).
    categories: BTreeMap<u32, (u32, u32, u32)>,
}

// ---------------------------------------------------------------------------
// Reading the rows.
// ---------------------------------------------------------------------------

/// A static item of the settings tree (what a binding's descriptor points at).
struct Node {
    item: usize,
    /// The item's component getter (vtable slot 1), as an RVA.
    getter: usize,
    category: Option<(u32, u32)>,
    section: Option<(u32, u32)>,
    label: Option<u32>,
    desc: Option<u32>,
    disabled_mark: bool,
    int_range: Option<(i32, i32)>,
}

/// The item a binding (`{node, parent, value}`) or a tree node refers to,
/// as `0x231f950`/`0x239deb0` find it.
///
/// Reads of the title's memory: each one checked first (committed, readable,
/// aligned; `read_u32`), so a stale or wrong pointer gives `None`, not a
/// fault.
///
/// # Safety
/// `at`: title memory (or 0) that no Rust value owns
/// or borrows, of objects alive for the call (on the UI thread), as
/// `crate::memcheck::read` requires.
unsafe fn rd_usize(at: usize) -> Option<usize> {
    // SAFETY: `at` as the caller promised (# Safety);
    // every other address is the title's image or an object read out of it,
    // read through `crate::memcheck`'s checked copies.
    unsafe {
        if at == 0 || at % 8 != 0 {
            return None;
        }
        crate::memcheck::read::<usize>(at)
    }
}

/// # Safety
/// `at`: title memory (or 0) that no Rust value owns
/// or borrows, of objects alive for the call (on the UI thread), as
/// `crate::memcheck::read` requires.
unsafe fn rd_u32(at: usize) -> Option<u32> {
    // SAFETY: `at` as the caller promised (# Safety);
    // every other address is the title's image or an object read out of it,
    // read through `crate::memcheck`'s checked copies.
    unsafe {
        if at == 0 || at % 4 != 0 {
            return None;
        }
        read_u32(at)
    }
}

/// # Safety
/// `at`: title memory (or 0) that no Rust value owns
/// or borrows, of objects alive for the call (on the UI thread), as
/// `crate::memcheck::read` requires.
unsafe fn rd_u8(at: usize) -> Option<u8> {
    // SAFETY: `at` as the caller promised (# Safety);
    // every other address is the title's image or an object read out of it,
    // read through `crate::memcheck`'s checked copies.
    unsafe {
        let word = read_u32(at & !3)?;
        Some((word >> ((at & 3) * 8)) as u8)
    }
}

/// An address inside the mapped title image.
fn in_image(at: usize) -> bool {
    let base = BASE.load(Ordering::Acquire);
    base != 0 && at > base && at < base + image_size(base)
}

/// # Safety
/// `pair` is a binding or tree node the title just handed over (each read
/// is checked).
unsafe fn item_of(pair: usize) -> usize {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        let node = rd_usize(pair).unwrap_or(0);
        if node != 0 {
            return rd_usize(node + 8).and_then(|desc| rd_usize(desc)).unwrap_or(0);
        }
        match rd_usize(pair + 8) {
            Some(parent) if parent != 0 => rd_usize(parent + 0x10).unwrap_or(0),
            _ => 0,
        }
    }
}

/// A component of a static item, by the cell holding its type id.
///
/// # Safety
/// `item` is a static item of the settings tree (vtable slot 1 = getter).
unsafe fn component(item: usize, cell: usize) -> Option<*const u32> {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        let base = BASE.load(Ordering::Acquire);
        // The static items, their vtables and getters are in the image: anything
        // else is not one of the settings tree's items and is not called.
        if !in_image(item) {
            return None;
        }
        let type_id = rd_u32(base + cell)?;
        let vtable = rd_usize(item).filter(|&v| in_image(v))?;
        let getter = rd_usize(vtable + 8).filter(|&g| in_image(g))?;
        // SAFETY: the item's getter, called as the title calls it
        // (`(item, type id) -> component or null`).
        let p = { std::mem::transmute::<usize, unsafe extern "C" fn(usize, u32) -> usize>(getter)(item, type_id) };
        // The components are the items' data in the image.
        (p != 0 && in_image(p) && read_u32(p & !3).is_some()).then_some(p as *const u32)
    }
}

/// # Safety
/// As [`item_of`].
unsafe fn node(pair: usize) -> Option<Node> {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        let base = BASE.load(Ordering::Acquire);
        // SAFETY: the caller's.
        let item = item_of(pair);
        if item == 0 {
            return None;
        }
        if !in_image(item) {
            return None;
        }
        let getter = rd_usize(item).and_then(|vt| rd_usize(vt + 8))?;
        let word = |p: Option<*const u32>, i: usize| p.and_then(|p| rd_u32(p as usize + 4 * i));
        // SAFETY: a static item of the tree in the image (checked).
        {
            let pair_of = |p: Option<*const u32>| Some((word(p, 0)?, word(p, 1)?));
            let int_max = word(component(item, TYPE_INT_MAX), 0).map(|v| v as i32);
            let int_min = word(component(item, TYPE_INT_MIN), 0).map_or(0, |v| v as i32);
            Some(Node {
                item,
                getter: getter.wrapping_sub(base),
                category: pair_of(component(item, TYPE_CATEGORY)),
                section: pair_of(component(item, TYPE_SECTION)),
                label: word(component(item, TYPE_LABEL), 0),
                desc: word(component(item, TYPE_DESC), 0),
                disabled_mark: component(item, TYPE_DISABLED).is_some(),
                int_range: int_max.map(|max| (int_min, max)),
            })
        }
    }
}

fn is_graphics(id: u32) -> bool {
    id == GRAPHICS || id == ADVANCED
}

/// A row of the Graphics/advanced lists: its own category, or none while
/// such a list is the one built (then it is a child of their sections).
fn graphics_row(n: &Node) -> bool {
    let listed = match n.category {
        Some((a, b)) => is_graphics(a) || is_graphics(b),
        None => is_graphics(LIST_CATEGORY.load(Ordering::Relaxed)),
    };
    // A page row by its item, whatever list was built last.
    listed
        || n.label.is_some_and(|l| PAGE_ROWS.iter().any(|r| r.1 == l))
        || UNLABELLED_ROWS.iter().any(|r| r.0 == n.getter)
}

fn describe(n: &Node) -> String {
    let mut s = format!("{} (getter {:#x}", label_text(n.label), PREFERRED + n.getter);
    if let Some((a, b)) = n.category {
        let _ = write!(s, ", category {a:08x} {}", category_name(a));
        if b != 0 {
            let _ = write!(s, "/{b:08x}");
        }
    }
    if let Some((t, o)) = n.section {
        let _ = write!(s, ", section {t:08x}/{o}");
    }
    if let Some((lo, hi)) = n.int_range {
        let _ = write!(s, ", integer {lo}..{hi}");
    }
    let _ = write!(s, ", disabled mark 5368 {})", if n.disabled_mark { "yes" } else { "no" });
    s
}

// ---------------------------------------------------------------------------
// T: the page's texts, reinserted at the title's text lookup.
// ---------------------------------------------------------------------------

/// What a text key of the page says.
#[derive(Clone)]
enum Text {
    /// A provider's words (`register_text_provider`).
    Static(&'static str),
    /// A row's label: the layer's option for its block field
    /// (`setting.<key>.label` of the layer's catalogue).
    Label(&'static str),
    /// A row's description (`setting.<key>.about`).
    About(&'static str),
    /// Our own text: English, Portuguese.
    Own(String, String),
}

fn portuguese() -> bool {
    larp_core::i18n::language().to_ascii_lowercase().starts_with("pt")
}

/// The words of a text key, in the layer's language.
fn words(t: &Text) -> String {
    use larp_game::settings::SETTINGS;
    let setting = |key: &str| SETTINGS.iter().find(|s| s.key == key);
    match t {
        Text::Label(key) => larp_core::i18n::lookup(&format!("setting.{key}.label"))
            .map(str::to_owned)
            .or_else(|| setting(key).map(|s| s.label.to_owned()))
            .unwrap_or_else(|| (*key).to_owned()),
        Text::About(key) => larp_core::i18n::lookup(&format!("setting.{key}.about"))
            .map(str::to_owned)
            .or_else(|| setting(key).map(|s| s.about.to_owned()))
            .unwrap_or_default(),
        Text::Own(en, pt) => if portuguese() { pt.clone() } else { en.clone() },
        Text::Static(w) => (*w).to_owned(),
    }
}

/// A module's own texts: `key -> words` (in the layer's language) for keys
/// no text database of the console build has.
pub type TextProvider = fn(u32) -> Option<&'static str>;
static PROVIDERS: Mutex<Vec<TextProvider>> = Mutex::new(Vec::new());

/// Adds a module's texts to the title's text lookup (the common service:
/// a key no database has is asked of every provider, then of the Graphics
/// page). Rows of any tab; needs the service in (`install_text_service`).
pub fn register_text_provider(provider: TextProvider) {
    let mut list = PROVIDERS.lock().unwrap_or_else(|e| e.into_inner());
    if !list.iter().any(|&p| p as usize == provider as usize) {
        list.push(provider);
    }
}

fn provided(key: u32) -> Option<Text> {
    let list = PROVIDERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    list.iter().find_map(|p| p(key)).map(Text::Static)
}

fn text_of(key: u32) -> Option<Text> {
    if let Some(t) = provided(key) {
        return Some(t);
    }
    if key == LOCK_TIP {
        return Some(Text::Static(lock_tip_words()));
    }
    if !(ACTIVE.load(Ordering::Acquire) && *TEXT) {
        return None;
    }
    if let Some((en, pt)) = own_row_text(key) {
        return Some(Text::Own(en.to_owned(), pt.to_owned()));
    }
    if let Some(t) = TEXTS.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Some(t.clone());
    }
    if let Some(t) = page_text(key) {
        return Some(t);
    }
    OWN_TEXTS
        .iter()
        .find(|t| t.0 == key)
        .map(|t| Text::Own(t.1.to_owned(), t.2.to_owned()))
}

/// The words of [`LOCK_TIP`], in the layer's language.
fn lock_tip_words() -> &'static str {
    larp_core::i18n::lookup("menu.graphics.restart_locked")
        .unwrap_or("Locked while playing: this setting makes the game rebuild its renderer.")
}

/// What a row's label says, from its `KNOWN` text, its block field's
/// inferred name or the layer's option for the field.
fn label_for(label: Option<u32>, field: Option<usize>) -> Option<Text> {
    let named = field.and_then(|at| FIELD_TEXTS.iter().find(|t| t.0 == at)).map(|t| (t.1, t.2));
    match (known(label).and_then(|k| k.text).or(named), field.and_then(option_key)) {
        (Some((en, pt)), _) => Some(Text::Own(en.to_owned(), pt.to_owned())),
        (None, Some(key)) => Some(Text::Label(key)),
        (None, None) => field.map(|at| Text::Own(format!("Graphics option +{at:#x}"), format!("Opção gráfica +{at:#x}"))),
    }
}

/// What a row's description says.
fn about_for(field: Option<usize>) -> Option<Text> {
    let at = field?;
    if let Some(t) = FIELD_TEXTS.iter().find(|t| t.0 == at) {
        return Some(Text::Own(t.3.to_owned(), t.4.to_owned()));
    }
    if let Some(key) = option_key(at) {
        return Some(Text::About(key));
    }
    Some(Text::Own(
        format!("The title's setting at +{at:#x} of its settings block; its effect is not measured yet."),
        format!("Ajuste do jogo em +{at:#x} do bloco de configurações; efeito ainda não medido."),
    ))
}

/// The layer's option for a settings block field.
fn option_key(at: usize) -> Option<&'static str> {
    use larp_game::settings::{SETTINGS, Target};
    SETTINGS
        .iter()
        .find(|s| matches!(s.target, Target::Field { at: f, .. } if f == at))
        .map(|s| s.key)
}

/// Notes what a row's label and description say, from its block field.
fn learn_texts(n: &Node, field: Option<usize>) {
    let mut texts = TEXTS.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(l), Some(t)) = (n.label, label_for(n.label, field)) {
        texts.entry(l).or_insert(t);
    }
    if let (Some(d), Some(t)) = (n.desc, about_for(field)) {
        texts.entry(d).or_insert(t);
    }
}

/// The settings list's row classes: every one is built on `0x23a3230`, which
/// puts the secondary vtables `0x61c5df0` at +8 and `0x61c5e20` at +0x10
/// (the subclasses of `0x23a1050` keep them); `0x23a4e10` then fills the
/// fields +0x18..+0x5c of exactly such an object. A field of a row is read
/// or written only after this check.
const ROW_VTABLE_2: usize = 0x061c_5df0;
const ROW_VTABLE_3: usize = 0x061c_5e20;
/// The quality row class (`0x23a1050`, enum `0x6d70d18`): its `vt+0x38` is
/// `0x23a3550`, whose range fields (+0x68..+0x7c) the extra steppers set.
const LEVEL_ROW_VTABLE: usize = 0x061c_aee0;
/// The unsigned stepper class (`0x23a1050` case 6): its `vt+0x38`
/// `0x23a4410` keeps the same fields (value +0x68, min +0x6c, max +0x70,
/// step +0x74, value - min +0x78, max - min +0x7c).
const U32_ROW_VTABLE: usize = 0x061c_ad60;

/// A row's class has the stepper fields +0x68..+0x7c.
///
/// # Safety
/// `row` passed `is_row`.
unsafe fn has_range(row: usize) -> bool {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        let base = BASE.load(Ordering::Acquire);
        matches!(rd_usize(row), Some(vt) if vt == base + LEVEL_ROW_VTABLE || vt == base + U32_ROW_VTABLE)
    }
}

/// After the walk (the rows' `vt+0x38` ran): the video rows' range
/// (`crate::videooptions::field_range`, for the adapter and monitor rows
/// whose items have no range components) and the host's value
/// (`field_shown`) in the row and in the block copy it is bound to.
///
/// # Safety
/// `list` is the list owner the walk just filled, on the title's thread.
unsafe fn video_rows(list: usize) {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        for (_, rows, count) in sections_of(list) {
            for j in 0..count {
                let Some(row) = rd_usize(rows + j * 8) else { continue };
                // SAFETY: `row_field` and `has_range` check the row's class first;
                // the fields written are those of the two stepper classes.
                {
                    let Some(field) = row_field(row) else { continue };
                    if !has_range(row) {
                        continue;
                    }
                    if let Some((lo, hi)) = crate::videooptions::field_range(field) {
                        ((row + 0x6c) as *mut i32).write(lo);
                        ((row + 0x70) as *mut i32).write(hi);
                        ((row + 0x74) as *mut i32).write(1);
                        ((row + 0x7c) as *mut i32).write(hi - lo);
                        let v = (rd_u32(row + 0x68).unwrap_or(0) as i32).clamp(lo, hi);
                        ((row + 0x78) as *mut i32).write(v - lo);
                    }
                    // In play a field of the restart list keeps the title's
                    // value in the copy: the host's would reach the title's
                    // set at "save settings?" and ask for its frame reset.
                    if restart_locked_now(field) {
                        if say_once(6, field, 0) {
                            tracing::info!(
                                "graphics menu: G2 row +{field:#x}: the host's value not put in the title's block copy while the game is in play (the title's restart list)"
                            );
                        }
                        continue;
                    }
                    if let Some(shown) = crate::videooptions::field_shown(field)
                        && let Some(value_at) = rd_usize(row + 0x50)
                    {
                        let lo = rd_u32(row + 0x6c).unwrap_or(0) as i32;
                        (value_at as *mut u32).write(shown);
                        ((row + 0x68) as *mut u32).write(shown);
                        ((row + 0x78) as *mut i32).write(shown as i32 - lo);
                        // The watch takes it as the start, not as a change.
                        if let Some(w) = WATCH.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|w| w.value_at == value_at) {
                            w.last = Some(shown);
                        }
                    }
                }
            }
        }
    }
}

/// The object is one of the settings list's rows.
///
/// # Safety
/// `row` is 0 or a pointer the title handed over as a row.
unsafe fn is_row(row: usize) -> bool {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        let base = BASE.load(Ordering::Acquire);
        if row == 0 || row % 8 != 0 || base == 0 || read_u32(row + 0x7c).is_none() {
            return false;
        }
        rd_usize(row + 8) == Some(base + ROW_VTABLE_2) && rd_usize(row + 0x10) == Some(base + ROW_VTABLE_3)
    }
}

/// A row whose conversion the console build removed gets the kept-but-unused
/// one of `OWN_CONVERSIONS` in its converter (`+0x58`).
///
/// # Safety
/// `row` is the row `0x23a4e10` just filled.
unsafe fn own_conversion(row: usize) {
    // SAFETY: the caller's row; `row_field` checks its class.
    let Some(field) = (unsafe { row_field(row) }) else { return };
    let Some(&(_, conversion)) = OWN_CONVERSIONS.iter().find(|c| c.0 == field) else { return };
    // SAFETY: the row's converter word (field of `0x23a4e10`).
    let was = unsafe {
        let at = (row + 0x58) as *mut u32;
        let was = at.read();
        at.write(conversion);
        was
    };
    if say_once(7, field, u64::from(was)) {
        tracing::info!(
            "graphics menu: V row of block field +{field:#x}: conversion {was:#010x} (not in the registry) -> {conversion:#010x} (kept, unused, its keys given our words)"
        );
    }
}

/// A row whose static item has no label or no description (the console
/// build dropped the component) gets keys of ours in its `Name` (`+0x1c`)
/// and description (`+0x20`), with their texts.
///
/// # Safety
/// `row` is the row `0x23a4e10` just filled.
unsafe fn name_unlabelled(row: usize) {
    // SAFETY: the caller's row; `row_field` checks its class.
    let Some(field) = (unsafe { row_field(row) }) else { return };
    let mut texts = TEXTS.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the row's label and description words (fields of `0x23a4e10`).
    unsafe {
        let label_at = (row + 0x1c) as *mut u32;
        if label_at.read() == 0
            && let Some(t) = label_for(None, Some(field))
        {
            let key = own_label_key(field);
            label_at.write(key);
            if texts.insert(key, t).is_none() {
                tracing::info!("graphics menu: T row of block field +{field:#x} had no label: key {key:#010x} of ours in its Name");
            }
        }
        let desc_at = (row + 0x20) as *mut u32;
        if desc_at.read() == 0
            && let Some(t) = about_for(Some(field))
        {
            let key = own_desc_key(field);
            desc_at.write(key);
            texts.insert(key, t);
        }
    }
}

type TextLookupFn = unsafe extern "C" fn(*mut u64, u32, u32, usize) -> usize;

/// An entry of the title's text class for `key`, made once: the class is
/// learnt from the entry of a key every language has.
///
/// # Safety
/// Inside the title's text lookup (its lock held).
unsafe fn entry_for(key: u32, text: &Text) -> Option<usize> {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        // One entry per key and language: a change of the layer's language
        // (F10) gives the next lookups the other words.
        let language = larp_core::i18n::language().to_owned();
        if let Some(&e) = ENTRIES.lock().unwrap_or_else(|e| e.into_inner()).get(&(key, language.clone())) {
            return Some(e);
        }
        let mut vtable = ENTRY_VTABLE.load(Ordering::Acquire);
        if vtable == 0 {
            let original = ORIGINAL_TEXT.load(Ordering::Acquire);
            let mut any_db: u64 = 0xffff_ffff_0000_0000;
            // SAFETY: the title's lookup as it was, with an invalid database
            // (every loaded one) and no database out, as its callers pass them.
            let probe = std::mem::transmute::<usize, TextLookupFn>(original)(&mut any_db, PROBE_TEXT_KEY, 0, 0);
            if probe == 0 {
                return None;
            }
            let base = BASE.load(Ordering::Acquire);
            // A text entry the title just found: 16 bytes (checked reads).
            let (vt, text) = (rd_usize(probe).unwrap_or(0), rd_usize(probe + 8).unwrap_or(0));
            let in_image = vt > base && vt < base + image_size(base);
            let readable = text != 0 && read_u32(text & !3).is_some();
            if !in_image || !readable {
                static SAID_BAD: AtomicBool = AtomicBool::new(false);
                if !SAID_BAD.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        entry = format_args!("{probe:#x}"),
                        vtable = format_args!("{vt:#x}"),
                        "graphics menu: T the title's text entry is not the 16-byte class expected: no texts given"
                    );
                }
                return None;
            }
            // SAFETY: a readable C string (the title's own text for the key).
            let sample = std::ffi::CStr::from_ptr(text as *const std::ffi::c_char).to_string_lossy().into_owned();
            ENTRY_VTABLE.store(vt, Ordering::Release);
            vtable = vt;
            tracing::info!(
                vtable = format_args!("{:#x}", PREFERRED + vt - base),
                "graphics menu: T the title's text entry class learnt from key {PROBE_TEXT_KEY:#010x} (\"{sample}\")"
            );
        }
        let words = words(text);
        let c = std::ffi::CString::new(words.replace('\0', "")).ok()?;
        let entry = Box::leak(Box::new([vtable, c.into_raw() as usize])) as *mut [usize; 2] as usize;
        ENTRIES.lock().unwrap_or_else(|e| e.into_inner()).insert((key, language.clone()), entry);
        tracing::info!("graphics menu: T text {key:#010x} reinserted ({language}): \"{words}\"");
        Some(entry)
    }
}

/// In place of `0x37580d0`: the title's lookup; a key of the page that no
/// database has gets our entry (the PC texts the console build left out).
unsafe extern "C" fn text_lookup_hook(db: *mut u64, key: u32, raw: u32, found_db: usize) -> usize {
    let original = ORIGINAL_TEXT.load(Ordering::Acquire);
    // SAFETY: the detour stored the copy before the hook could be reached.
    let entry = unsafe { std::mem::transmute::<usize, TextLookupFn>(original)(db, key, raw, found_db) };
    if entry != 0 || key == 0 {
        return entry;
    }
    let _timed = crate::memcheck::timed(crate::memcheck::Hook::GraphicsMenu);
    if let Some(text) = text_of(key) {
        // SAFETY: inside the title's lookup.
        if let Some(ours) = unsafe { entry_for(key, &text) } {
            return ours;
        }
        return entry;
    }
    if ACTIVE.load(Ordering::Acquire)
        && is_graphics(LIST_CATEGORY.load(Ordering::Relaxed))
        && MISSING_SAID.load(Ordering::Relaxed) < 400
        && say_once(3, key as usize, 0)
    {
        MISSING_SAID.fetch_add(1, Ordering::Relaxed);
        tracing::info!("graphics menu: T the page asked for text {key:#010x}: in no database, nothing of ours");
    }
    entry
}

// ---------------------------------------------------------------------------
// G0/G1: the tabs.
// ---------------------------------------------------------------------------

type RegisterAllFn = unsafe extern "C" fn(usize) -> u64;
type RegisterOneFn = unsafe extern "C" fn(usize, *const u32, u32, u32, u32) -> u64;
type BuildListFn = unsafe extern "C" fn(usize, *const u32) -> u64;
type FilterFn = unsafe extern "C" fn(usize, usize) -> u64;
type TermFn = unsafe extern "C" fn(usize) -> u64;

/// In place of `0x23a5790`: the title's registration, noted.
unsafe extern "C" fn register_one_hook(provider: usize, id: *const u32, name: u32, text: u32, style: u32) -> u64 {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        // The title's argument, a 4-byte id it reads too (checked read).
        let tab = rd_u32(id as usize).unwrap_or(0);
        let original = ORIGINAL_REGISTER_ONE.load(Ordering::Acquire);
        // G1, first: the title's first registration inside `0x23a5590` is
        // preceded by Graphics', through the same function.
        let first = REGISTERED.with(|r| r.borrow().as_ref().is_some_and(|l| l.is_empty()));
        if first && tab != GRAPHICS && *TAB && *FIRST && ACTIVE.load(Ordering::Acquire) {
            let graphics = GRAPHICS;
            // SAFETY: the title's function as it was, with the provider it is
            // registering tabs on and arguments as its own calls pass them.
            {
                std::mem::transmute::<usize, RegisterOneFn>(original)(
                    provider,
                    &graphics,
                    GRAPHICS_NAME,
                    GRAPHICS_TEXT,
                    STYLE_DEFAULT,
                )
            };
            REGISTERED.with(|r| {
                if let Some(list) = r.borrow_mut().as_mut() {
                    list.push((GRAPHICS, GRAPHICS_NAME, GRAPHICS_TEXT, STYLE_DEFAULT));
                }
            });
        }
        REGISTERED.with(|r| {
            if let Some(list) = r.borrow_mut().as_mut() {
                list.push((tab, name, text, style));
            }
        });
        // SAFETY: the detour stored the copy before the hook could be reached.
        std::mem::transmute::<usize, RegisterOneFn>(original)(provider, id, name, text, style)
    }
}

/// In place of `0x23a5590`: the title's tabs (Graphics first, by the hook
/// above), or (`LARP_GRAPHICS_MENU_FIRST=0`) Graphics last.
unsafe extern "C" fn register_all_hook(provider: usize) -> u64 {
    REGISTERED.with(|r| *r.borrow_mut() = Some(Vec::new()));
    let original = ORIGINAL_REGISTER_ALL.load(Ordering::Acquire);
    // SAFETY: the detour stored the copy before the hook could be reached.
    let result = unsafe { std::mem::transmute::<usize, RegisterAllFn>(original)(provider) };
    let opening = OPENINGS.fetch_add(1, Ordering::Relaxed) + 1;
    let titles = REGISTERED.with(|r| r.borrow().clone().unwrap_or_default());
    let mut added = "no (LARP_GRAPHICS_MENU=log or LARP_GRAPHICS_MENU_TAB=0)";
    if *TAB && ACTIVE.load(Ordering::Acquire) {
        if titles.first().is_some_and(|t| t.0 == GRAPHICS) && *FIRST {
            added = "yes, first, by the title's 0x23a5790 before its first tab";
        } else if titles.iter().any(|t| t.0 == GRAPHICS) {
            added = "no: the title registered it itself";
        } else {
            let id = GRAPHICS;
            let base = BASE.load(Ordering::Acquire);
            // SAFETY: the title's own function (detoured: the hook above notes
            // it), with the provider the title just registered its tabs on and
            // arguments as its own calls pass them; it copies the id.
            unsafe {
                std::mem::transmute::<usize, RegisterOneFn>(base + REGISTER_ONE)(
                    provider,
                    &id,
                    GRAPHICS_NAME,
                    GRAPHICS_TEXT,
                    STYLE_DEFAULT,
                )
            };
            added = "yes, last, by the title's 0x23a5790";
        }
    }
    let all = REGISTERED.with(|r| r.borrow_mut().take().unwrap_or_default());
    let list: Vec<String> = all
        .iter()
        .enumerate()
        .map(|(i, &(id, name, text, style))| {
            format!("{i}:{} {id:08x} (name {name:08x}, text {text:08x}, style {style:08x})", category_name(id))
        })
        .collect();
    tracing::info!(
        provider = format_args!("{provider:#x}"),
        opening,
        "graphics menu: G0 settings opened: {} tabs registered: {}; G1 Graphics tab added: {added}",
        all.len(),
        list.join(", ")
    );
    result
}

type SelectFirstFn = unsafe extern "C" fn(usize) -> u64;
type SetTabIndexFn = unsafe extern "C" fn(*mut u32, u32, u32) -> u64;
type BuildTabFn = unsafe extern "C" fn(usize) -> u64;

/// In place of `0x23ad150`: with Graphics first, the screen still opens on
/// the tab the title puts first (index 1 now), by the function's own two
/// calls; `LARP_GRAPHICS_MENU_START=graphics` leaves it on Graphics.
unsafe extern "C" fn select_first_hook(provider: usize) -> u64 {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        let original = ORIGINAL_SELECT_FIRST.load(Ordering::Acquire);
        if *FIRST && *TAB && !*START_GRAPHICS && ACTIVE.load(Ordering::Acquire) {
            // The provider's tab list as the function reads it (checked reads;
            // the count through the list's own vtable, in the image).
            let list = provider + TABS;
            let count_fn = rd_usize(list).and_then(|vt| rd_usize(vt + 0x78)).filter(|&f| in_image(f));
            let second = count_fn.and_then(|f| {
                // SAFETY: the list's count method, as the function calls it.
                let n = { std::mem::transmute::<usize, unsafe extern "C" fn(usize) -> u32>(f)(list) };
                let data = rd_usize(provider + TABS_DATA).filter(|&d| d != 0)?;
                if n < 2 {
                    return None;
                }
                let first = rd_usize(data).filter(|&t| t != 0)?;
                let second = rd_usize(data + 8).filter(|&t| t != 0)?;
                (rd_u32(first + TAB_ID)? == GRAPHICS).then(|| rd_u32(second + TAB_ID)).flatten()
            });
            if let Some(id) = second {
                let base = BASE.load(Ordering::Acquire);
                // SAFETY: the title's two calls of `0x23ad150`, with index 1.
                {
                    std::mem::transmute::<usize, SetTabIndexFn>(base + SET_TAB_INDEX)((provider + TAB_INDEX) as *mut u32, 1, 0);
                    std::mem::transmute::<usize, BuildTabFn>(base + BUILD_TAB)(provider);
                }
                if say_once(4, 0, 0) {
                    tracing::info!(
                        "graphics menu: G1 the screen opens on tab 1 ({} {id:08x}), the title's first, with Graphics first (LARP_GRAPHICS_MENU_START=graphics opens on Graphics)",
                        category_name(id)
                    );
                }
                return 0;
            }
        }
        // SAFETY: the detour stored the copy before the hook could be reached.
        std::mem::transmute::<usize, SelectFirstFn>(original)(provider)
    }
}

/// In place of `0x23a4e10(row)`: the title's fill, then (Graphics rows,
/// and the first rows of the Display tab to compare) what the row holds.
unsafe extern "C" fn row_init_hook(row: usize) -> u64 {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        let original = ORIGINAL_ROW_INIT.load(Ordering::Acquire);
        // SAFETY: the detour stored the copy before the hook could be reached.
        let result = std::mem::transmute::<usize, TermFn>(original)(row);
        // SAFETY: a pointer the title handed over; the class is checked first.
        if !is_row(row) {
            return result;
        }
        // SAFETY: the row's binding at +0x40 (the function reads it the same way).
        let Some(n) = node(row + 0x40) else { return result };
        let tab = LIST_CATEGORY.load(Ordering::Relaxed);
        let mine = graphics_row(&n);
        if mine && *TEXT && ACTIVE.load(Ordering::Acquire) {
            // SAFETY: the row the title just filled.
            {
                name_unlabelled(row);
                own_conversion(row);
            }
        }
        if !mine && !(tab == 0x8cb1_18f1 && ROWS_SAID.load(Ordering::Relaxed) < 24) {
            return result;
        }
        if !say_once(5, n.item, u64::from(tab)) {
            return result;
        }
        ROWS_SAID.fetch_add(u64::from(!mine), Ordering::Relaxed);
        let base = BASE.load(Ordering::Acquire);
        // SAFETY: the row object the title just filled (fields of `0x23a4e10`).
        let (vt, f18, f1c, f20, f24, f28, f30, f34, enabled, state, enabled39, f58, f5c) = {
            let r = |o: usize| rd_u32(row + o).unwrap_or(0);
            let b = |o: usize| rd_u8(row + o).unwrap_or(0);
            (
                rd_usize(row).unwrap_or(0),
                r(0x18),
                r(0x1c),
                r(0x20),
                r(0x24),
                r(0x28),
                r(0x30),
                r(0x34),
                b(0x3a),
                b(0x38),
                b(0x39),
                r(0x58),
                r(0x5c),
            )
        };
        tracing::info!(
            "graphics menu: R row of tab {} {tab:08x}: {} class {:#x}; +0x18 {f18:#x} label +0x1c {f1c:08x} desc +0x20 {f20:08x} +0x24 {f24:#x} +0x28 {f28:#x} +0x30 {f30:#x} converter +0x34 {f34:08x} state +0x38 {state} Enabled +0x39 {enabled39} CanRestoreDefault +0x3a {enabled} converter +0x58 {f58:08x} +0x5c {f5c:#x}",
            category_name(tab),
            describe(&n),
            PREFERRED + vt.wrapping_sub(base)
        );
        result
    }
}

// ---------------------------------------------------------------------------
// E: rows other modules add to the Graphics tab (the extension point).
// ---------------------------------------------------------------------------

/// The section of the Graphics tab a row of another module goes into: the
/// section of the title's row bound to `Graphics` texture quality (+0x4d4),
/// `Advanced` async compute (+0x4f0), `Video` sync interval (+0x664).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExtraSection {
    Graphics,
    Advanced,
    Video,
}

impl ExtraSection {
    fn anchor(self) -> usize {
        match self {
            ExtraSection::Graphics => 0x4d4,
            ExtraSection::Advanced => 0x4f0,
            ExtraSection::Video => 0x664,
        }
    }
}

/// What a row of another module shows.
#[derive(Clone, Debug)]
pub enum ExtraKind {
    /// A list of values (arrows), each with its words (English, Portuguese);
    /// the value is the index. At most 10 values (the largest kept-but-unused
    /// conversion of the registry).
    Stepper(Vec<(String, String)>),
    /// On/off (0/1).
    Toggle,
}

/// A row another module adds: the title builds it with its own factory from
/// a row of the same kind (a quality row for a stepper, a switch for a
/// toggle) whose binding points at a value of ours; the texts go through
/// the text service, the value texts through a kept-but-unused conversion.
#[derive(Clone, Debug)]
pub struct ExtraRow {
    /// A stable name (its text keys are `joaat("LARP_EXT_LABEL_<id>")`...).
    pub id: &'static str,
    pub section: ExtraSection,
    /// The title's row it follows (its settings block field); none: last.
    pub after: Option<usize>,
    pub label: (String, String),
    pub about: (String, String),
    pub kind: ExtraKind,
    /// The value now (read when the tab is built).
    pub read: fn() -> i32,
    /// A value the player chose on the page.
    pub write: fn(i32),
}

struct ExtraSlot {
    row: ExtraRow,
    /// The value the title's row is bound to (ours, kept for good).
    cell: &'static std::sync::atomic::AtomicI32,
    /// The binding `{node, parent, value}` given to the factory (ours).
    triple: &'static mut [usize; 3],
    conversion: Option<u32>,
    last: Option<i32>,
}

static EXTRA: Mutex<Vec<ExtraSlot>> = Mutex::new(Vec::new());

/// Adds rows of another module to the Graphics tab (from the next build of
/// its list on). Rows whose id is there already are replaced. A stepper
/// row needs a free conversion (7 in all) and at most 10 values: one that
/// gets none is left out, with a warning.
pub fn add_extra_rows(rows: Vec<ExtraRow>) {
    let mut slots = EXTRA.lock().unwrap_or_else(|e| e.into_inner());
    for row in rows {
        slots.retain(|s| s.row.id != row.id);
        let conversion = match &row.kind {
            ExtraKind::Toggle => None,
            ExtraKind::Stepper(values) => {
                let taken: Vec<u32> = slots.iter().filter_map(|s| s.conversion).collect();
                let free = CONVERSION_POOL
                    .iter()
                    .filter(|c| !taken.contains(&c.0) && c.1.len() >= values.len())
                    .min_by_key(|c| c.1.len());
                match free {
                    Some(c) => Some(c.0),
                    None => {
                        tracing::warn!(
                            id = row.id,
                            values = values.len(),
                            "graphics menu: E no free conversion for this stepper (7 in all, at most 10 values): row left out"
                        );
                        continue;
                    }
                }
            }
        };
        let cell: &'static std::sync::atomic::AtomicI32 = Box::leak(Box::new(std::sync::atomic::AtomicI32::new(0)));
        let triple: &'static mut [usize; 3] = Box::leak(Box::new([0usize; 3]));
        let mut texts = TEXTS.lock().unwrap_or_else(|e| e.into_inner());
        texts.insert(joaat(&format!("LARP_EXT_LABEL_{}", row.id)), Text::Own(row.label.0.clone(), row.label.1.clone()));
        texts.insert(joaat(&format!("LARP_EXT_DESC_{}", row.id)), Text::Own(row.about.0.clone(), row.about.1.clone()));
        if let (Some(c), ExtraKind::Stepper(values)) = (conversion, &row.kind)
            && let Some(pool) = CONVERSION_POOL.iter().find(|p| p.0 == c)
        {
            for (key, (en, pt)) in pool.1.iter().zip(values) {
                texts.insert(*key, Text::Own(en.clone(), pt.clone()));
            }
        }
        drop(texts);
        tracing::info!(id = row.id, section = ?row.section, conversion = ?conversion, "graphics menu: E row of another module registered");
        EXTRA_CELLS.lock().unwrap_or_else(|e| e.into_inner()).push(cell as *const _ as usize);
        slots.push(ExtraSlot { row, cell, triple, conversion, last: None });
    }
}

/// A value address is one of the extra rows' (not a settings block field).
fn is_extra_cell(at: usize) -> bool {
    // Its own lock: the factory reaches the watch while the rows are built.
    EXTRA_CELLS.lock().unwrap_or_else(|e| e.into_inner()).contains(&at)
}
static EXTRA_CELLS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// The settings rows' pool (`[0x75277b8]`, made at start by `0x5b03840`;
/// elements of 0x90 bytes, 80 in the title's `gameconfig`): every row the
/// factory `0x23a1050` makes is taken from it. Its free head (`+0x20`, the
/// element's index in the low 32 bits) is `0x1fffe` when none is left; the
/// count in use is at `+0x10`.
const ROW_POOL: usize = 0x0752_77b8;
const ROW_POOL_EMPTY: u32 = 0x1fffe;

/// The settings rows' pool has a free element (checked reads).
fn row_pool_has_room(base: usize) -> bool {
    // SAFETY: every address here is the title's image or an object read out
    // of it (its globals, its live UI objects), read through
    // `crate::memcheck`'s checked copies; no Rust value owns that memory.
    unsafe {
        crate::memcheck::read::<usize>(base + ROW_POOL)
            .filter(|&pool| pool != 0 && pool % 8 == 0)
            .and_then(|pool| crate::memcheck::read::<u32>(pool + 0x20))
            .is_some_and(|head| head != ROW_POOL_EMPTY)
    }
}

fn row_pool_used(base: usize) -> u32 {
    // SAFETY: every address here is the title's image or an object read out
    // of it (its globals, its live UI objects), read through
    // `crate::memcheck`'s checked copies; no Rust value owns that memory.
    unsafe {
        crate::memcheck::read::<usize>(base + ROW_POOL)
            .filter(|&pool| pool != 0 && pool % 8 == 0)
            .and_then(|pool| crate::memcheck::read::<u32>(pool + 0x10))
            .unwrap_or(0)
    }
}

type MakeRowFn = unsafe extern "C" fn(*const usize) -> usize;
type RowStepFn = unsafe extern "C" fn(usize) -> u64;
type GrowFn = unsafe extern "C" fn(usize, u32) -> u64;

/// Builds the extra rows into the Graphics list (inside `0x239e0a0`, after the
/// walk, before the sections are sorted): as the filter does (factory,
/// `vt+0x38`, `vt+0x40`, into the section's array), from a donor row's
/// node and parent with a value of ours.
///
/// # Safety
/// `list` is the list owner the walk just filled, on the title's thread.
unsafe fn build_extra_rows(list: usize) {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        let mut slots = EXTRA.lock().unwrap_or_else(|e| e.into_inner());
        if slots.is_empty() {
            return;
        }
        let base = BASE.load(Ordering::Acquire);
        // Donors (node, parent of a quality row and of a switch) and anchors
        // (checked reads; `row_field` checks each row's class).
        let mut stepper_donor = None;
        let mut toggle_donor = None;
        let mut section_of = HashMap::new();
        for (section, rows, count) in sections_of(list) {
            for j in 0..count {
                let Some(row) = rd_usize(rows + j * 8) else { continue };
                // SAFETY: a pointer of the section's array; checked by `row_field`.
                let Some(field) = row_field(row) else { continue };
                section_of.insert(field, section);
                let node = rd_usize(row + 0x40).unwrap_or(0);
                let desc = if node != 0 { rd_usize(node + 8).unwrap_or(0) } else { 0 };
                let kind = if desc != 0 { rd_u8(desc + 0x1c).unwrap_or(0xff) } else { 0xff };
                let Some(parent) = rd_usize(row + 0x48) else { continue };
                if node == 0 {
                    continue;
                }
                if field == 0x4d4 && kind == 0x0e {
                    stepper_donor = Some((node, parent));
                }
                if field == 0x4f0 && kind == 0x00 {
                    toggle_donor = Some((node, parent));
                }
            }
        }
        // SAFETY: the title's factory and row methods, called as the filter
        // calls them; every row checked (`is_row`) before its fields are used.
        {
            let make: MakeRowFn = std::mem::transmute(base + ROW_MAKE);
            let grow: GrowFn = std::mem::transmute(base + GROW);
            let mut made = Vec::new();
            for slot in slots.iter_mut() {
                let donor = match slot.row.kind {
                    ExtraKind::Stepper(_) => stepper_donor,
                    ExtraKind::Toggle => toggle_donor,
                };
                let (Some((node, parent)), Some(&section)) = (donor, section_of.get(&slot.row.section.anchor())) else {
                    if say_once(8, slot.row.id.as_ptr() as usize, 0) {
                        tracing::warn!(id = slot.row.id, "graphics menu: E no donor row or section in this list: row left out");
                    }
                    continue;
                };
                // The factory takes the row from the title's pool and stops on
                // an `int3` (`0x23a31bf`) when the pool has none left.
                if !row_pool_has_room(base) {
                    if say_once(10, 0, 0) {
                        tracing::warn!(
                            id = slot.row.id,
                            used = row_pool_used(base),
                            "graphics menu: E the settings rows' pool (0x75277b8) is full: this row and the next are left out"
                        );
                    }
                    continue;
                }
                let value = (slot.row.read)();
                slot.cell.store(value, Ordering::Release);
                slot.last = Some(value);
                slot.triple[0] = node;
                slot.triple[1] = parent;
                slot.triple[2] = slot.cell as *const _ as usize;
                let row = make(slot.triple.as_ptr());
                if !is_row(row) {
                    tracing::warn!(id = slot.row.id, row = format_args!("{row:#x}"), "graphics menu: E the factory gave no settings row: left out");
                    continue;
                }
                let (Some(step38), Some(step40)) = (
                    rd_usize(row).and_then(|vt| rd_usize(vt + 0x38)).filter(|&f| in_image(f)),
                    rd_usize(row).and_then(|vt| rd_usize(vt + 0x40)).filter(|&f| in_image(f)),
                ) else {
                    continue;
                };
                std::mem::transmute::<usize, RowStepFn>(step38)(row);
                std::mem::transmute::<usize, RowStepFn>(step40)(row);
                // Our texts, conversion and range (fields of `0x23a4e10` and
                // `0x23a3550`: min +0x6c, max +0x70, step +0x74).
                ((row + 0x1c) as *mut u32).write(joaat(&format!("LARP_EXT_LABEL_{}", slot.row.id)));
                ((row + 0x20) as *mut u32).write(joaat(&format!("LARP_EXT_DESC_{}", slot.row.id)));
                let level_class = rd_usize(row) == Some(base + LEVEL_ROW_VTABLE);
                if let (ExtraKind::Stepper(values), Some(c), true) = (&slot.row.kind, slot.conversion, level_class) {
                    let max = values.len().saturating_sub(1) as i32;
                    ((row + 0x58) as *mut u32).write(c);
                    ((row + 0x6c) as *mut i32).write(0);
                    ((row + 0x70) as *mut i32).write(max);
                    ((row + 0x74) as *mut i32).write(1);
                    ((row + 0x78) as *mut i32).write(value.clamp(0, max));
                    ((row + 0x7c) as *mut i32).write(max);
                }
                // Into the section's array, as the filter does.
                let (Some(count), Some(capacity)) = (rd_u32(section + 4), rd_u32(section)) else { continue };
                if count > capacity {
                    continue;
                }
                if count == capacity {
                    grow(section, count + if count >= 2 { count >> 1 } else { 1 });
                }
                let Some(rows) = rd_usize(section + 8).filter(|&r| r != 0 && read_u32(r + count as usize * 8).is_some()) else {
                    continue;
                };
                ((rows + count as usize * 8) as *mut usize).write(row);
                ((section + 4) as *mut u32).write(count + 1);
                EXTRA_ROWS.lock().unwrap_or_else(|e| e.into_inner()).insert(row, slot.row.after);
                made.push(slot.row.id);
            }
            if !made.is_empty() && say_once(9, made.len(), 0) {
                tracing::info!("graphics menu: E rows of other modules built into the Graphics list: {}", made.join(", "));
            }
        }
    }
}

/// The extra rows of the last build, and the row they follow (for the order).
static EXTRA_ROWS: LazyLock<Mutex<HashMap<usize, Option<usize>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Each frame (with the watch): an extra row's value the player changed goes
/// to its module.
fn extra_frame() {
    let Ok(mut slots) = EXTRA.try_lock() else { return };
    let mut calls = Vec::new();
    for slot in slots.iter_mut() {
        let now = slot.cell.load(Ordering::Acquire);
        let now = if matches!(slot.row.kind, ExtraKind::Toggle) { now & 0xff } else { now };
        if slot.last.is_some_and(|l| l != now) {
            calls.push((slot.row.id, slot.row.write, now));
        }
        slot.last = Some(now);
    }
    drop(slots);
    for (id, write, value) in calls {
        tracing::info!(id, value, "graphics menu: E row of another module changed on the page");
        write(value);
    }
}

type SectionsFn = unsafe extern "C" fn(usize, *mut i32) -> u64;

/// The list owner's sections (`+0x21c` count, `+0x220` entries of 0x20
/// bytes) as `(entry, rows, count)`, every read checked and `count <=
/// capacity`.
///
/// # Safety
/// `list`: title memory (or 0) that no Rust value owns
/// or borrows, of objects alive for the call (on the UI thread), as
/// `crate::memcheck::read` requires.
unsafe fn sections_of(list: usize) -> Vec<(usize, usize, usize)> {
    // SAFETY: `list` as the caller promised (# Safety);
    // every other address is the title's image or an object read out of it,
    // read through `crate::memcheck`'s checked copies.
    unsafe {
        let mut out = Vec::new();
        let Some(n) = rd_u32(list + 0x21c) else { return out };
        let Some(entries) = rd_usize(list + 0x220).filter(|&e| e != 0) else { return out };
        for i in 0..(n as usize).min(64) {
            let section = entries + i * 0x20;
            let (Some(capacity), Some(count), Some(rows)) = (rd_u32(section), rd_u32(section + 4), rd_usize(section + 8)) else {
                continue;
            };
            let count = count as usize;
            if rows == 0 || count > capacity as usize || count > 512 || read_u32(rows + count.saturating_sub(1) * 8).is_none() {
                continue;
            }
            out.push((section, rows, count));
        }
        out
    }
}

/// The settings block field a row (list item) is bound to.
///
/// # Safety
/// `row` is a row the list build just made (binding at +0x40).
unsafe fn row_field(row: usize) -> Option<usize> {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        let copy = BLOCK_COPY.load(Ordering::Acquire);
        // SAFETY: the caller's row (its class checked before any field is read).
        if copy == 0 || !is_row(row) {
            return None;
        }
        // The row's binding `{node, parent, value}` at +0x40.
        let value_at = rd_usize(row + 0x50)?;
        (value_at >= copy && value_at - copy < larp_game::settings::BLOCK_SIZE).then(|| value_at - copy)
    }
}

/// In place of `0x239e0a0`: for the Graphics tab, each section's rows are
/// put in RDR2's order first (`ORDER`, by block field; others after, in the
/// title's order), then the title sorts the sections and counts as before.
unsafe extern "C" fn sections_hook(list: usize, count: *mut i32) -> u64 {
    let original = ORIGINAL_SECTIONS.load(Ordering::Acquire);
    if ACTIVE.load(Ordering::Acquire) && LIST_CATEGORY.load(Ordering::Relaxed) == GRAPHICS {
        EXTRA_ROWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        // SAFETY: the list owner the walk just filled.
        unsafe {
            video_rows(list);
            build_extra_rows(list);
        }
    }
    if *ORDER_ON && ACTIVE.load(Ordering::Acquire) && LIST_CATEGORY.load(Ordering::Relaxed) == GRAPHICS {
        let extras = EXTRA_ROWS.lock().unwrap_or_else(|e| e.into_inner()).clone();
        // SAFETY: the list owner the walk just filled (fields read by the
        // function itself and by `0x239e120`).
        unsafe {
            let sections = sections_of(list);
            let n = sections.len();
            let mut said = Vec::new();
            for (section, rows, rows_n) in sections {
                let id = rd_u32(section + 0x10).unwrap_or(0);
                if rows_n < 2 {
                    said.push(format!("{id:08x}: {rows_n} rows"));
                    continue;
                }
                let slice = std::slice::from_raw_parts_mut(rows as *mut usize, rows_n);
                let rank = |(i, &row): (usize, &usize)| {
                    // An extra row right after the row it follows, else last.
                    if let Some(after) = extras.get(&row) {
                        return match after.and_then(|a| ORDER.iter().position(|&o| o == a)) {
                            Some(p) => (1, p, 10_000 + i),
                            None => (3, 0, i),
                        };
                    }
                    let at = row_field(row);
                    match at.and_then(|at| ORDER.iter().position(|&o| o == at)) {
                        Some(p) => (1, p, i),
                        None => (if at.is_some() { 2 } else { 0 }, 0, i),
                    }
                };
                let mut keyed: Vec<((u8, usize, usize), usize)> =
                    slice.iter().enumerate().map(|e| (rank(e), *e.1)).map(|((a, b, c), r)| ((a as u8, b, c), r)).collect();
                keyed.sort_by_key(|k| k.0);
                let moved = keyed.iter().enumerate().filter(|(i, k)| k.0 .2 != *i).count();
                for (dst, (_, row)) in slice.iter_mut().zip(keyed) {
                    *dst = row;
                }
                said.push(format!("{id:08x}: {rows_n} rows, {moved} moved"));
            }
            if say_once(6, n, 0) {
                tracing::info!("graphics menu: O Graphics rows put in RDR2's order: sections {}", said.join("; "));
            }
        }
    }
    // SAFETY: the detour stored the copy before the hook could be reached.
    unsafe { std::mem::transmute::<usize, SectionsFn>(original)(list, count) }
}

// ---------------------------------------------------------------------------
// G0: the list builds and the filter.
// ---------------------------------------------------------------------------

/// In place of `0x239d470`: the build, with the filter's nodes counted.
unsafe extern "C" fn build_list_hook(list: usize, category: *const u32) -> u64 {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        // The title's argument, the tab's id it reads too (checked read).
        let tab = rd_u32(category as usize).unwrap_or(0);
        LIST_CATEGORY.store(tab, Ordering::Relaxed);
        WALK.with(|w| {
            *w.borrow_mut() = Some(Walk {
                tab,
                nodes: 0,
                plain: 0,
                plain_disabled_mark: 0,
                categories: BTreeMap::new(),
            })
        });
        let original = ORIGINAL_BUILD_LIST.load(Ordering::Acquire);
        // SAFETY: the detour stored the copy before the hook could be reached.
        let result = std::mem::transmute::<usize, BuildListFn>(original)(list, category);
        let build = BUILDS.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(w) = WALK.with(|w| w.borrow_mut().take()) {
            summarize(&w, build);
        }
        result
    }
}

fn summarize(w: &Walk, build: u64) {
    let mut cats = String::new();
    for (&id, &(seen, kept, marked)) in &w.categories {
        let _ = write!(cats, " {} {id:08x}: {seen} nodes, {kept} kept, {marked} marked;", category_name(id));
    }
    let gfx = w.categories.get(&GRAPHICS).copied().unwrap_or_default();
    let adv = w.categories.get(&ADVANCED).copied().unwrap_or_default();
    let summary = format!(
        "{} nodes,{cats} {} without a category ({} marked)",
        w.nodes, w.plain, w.plain_disabled_mark
    );
    let mut last = LAST_SUMMARY.lock().unwrap_or_else(|e| e.into_inner());
    if last.get(&w.tab) == Some(&summary) {
        return;
    }
    last.insert(w.tab, summary.clone());
    drop(last);
    tracing::info!(
        build,
        "graphics menu: G0 list of tab {} {:08x} built: graphics nodes {} (kept {}), advanced nodes {} (kept {}); all: {summary}",
        category_name(w.tab),
        w.tab,
        gfx.0,
        gfx.1,
        adv.0,
        adv.1
    );
    if gfx.0 == 0 && adv.0 == 0 {
        tracing::warn!(
            "graphics menu: G0 no Graphics/advanced node in the settings tree: the blocks are not instanced (type 0x6c37010); the tab would list nothing"
        );
    }
}

/// In place of `0x239deb0`: the title's verdict, the node counted.
unsafe extern "C" fn filter_hook(walk: usize, pair: usize) -> u64 {
    let original = ORIGINAL_FILTER.load(Ordering::Acquire);
    // SAFETY: the detour stored the copy before the hook could be reached.
    let result = unsafe { std::mem::transmute::<usize, FilterFn>(original)(walk, pair) };
    if pair == 0 {
        return result;
    }
    // SAFETY: the node the title's walk just handed to its filter.
    let Some(n) = (unsafe { node(pair) }) else { return result };
    WALK.with(|w| {
        let mut w = w.borrow_mut();
        let Some(w) = w.as_mut() else { return };
        w.nodes += 1;
        match n.category {
            Some((a, b)) => {
                // Kept as the filter keeps it: either id is the tab's.
                let kept = a == w.tab || b == w.tab;
                let e = w.categories.entry(a).or_default();
                e.0 += 1;
                e.1 += u32::from(kept);
                e.2 += u32::from(n.disabled_mark);
            }
            None => {
                w.plain += 1;
                w.plain_disabled_mark += u32::from(n.disabled_mark);
            }
        }
    });
    if let Some((a, _)) = n.category
        && is_graphics(a)
        && say_once(0, n.item, 0)
    {
        tracing::info!("graphics menu: G0 node {}", describe(&n));
    }
    result
}

// ---------------------------------------------------------------------------
// G2 (measure only): the rows' CanRestoreDefault; G3: their values.
// ---------------------------------------------------------------------------

/// In place of `0x231f950`: 1 for a Graphics/advanced row (G2).
unsafe extern "C" fn not_disabled_hook(pair: usize) -> u64 {
    let original = ORIGINAL_NOT_DISABLED.load(Ordering::Acquire);
    // SAFETY: the detour stored the copy before the hook could be reached.
    let result = unsafe { std::mem::transmute::<usize, TermFn>(original)(pair) };
    if pair == 0 {
        return result;
    }
    // SAFETY: the row's binding (`&row + 0x40`, the callers' code compared).
    let Some(n) = (unsafe { node(pair) }) else { return result };
    if !graphics_row(&n) {
        return result;
    }
    // SAFETY: as above.
    unsafe { watch(&n, pair) };
    let title = result & 0xff != 0;
    let enable = *ENABLE && ACTIVE.load(Ordering::Acquire);
    if enable {
        if say_once(1, n.item, 1) {
            tracing::info!(
                "graphics menu: G2 (measure) CanRestoreDefault term 0x231f950 -> 1 (the title said {}) for {}",
                u8::from(title),
                describe(&n)
            );
        }
        return 1;
    }
    if say_once(1, n.item, 0) {
        tracing::info!("graphics menu: G0 row {}: 0x231f950 = {} (1 = not disabled)", describe(&n), u8::from(title));
    }
    result
}

/// In place of `0x231fdd0`: 0 for a Graphics/advanced row (G2).
unsafe extern "C" fn locked_hook(pair: usize) -> u64 {
    let original = ORIGINAL_LOCKED.load(Ordering::Acquire);
    // SAFETY: the detour stored the copy before the hook could be reached.
    let result = unsafe { std::mem::transmute::<usize, TermFn>(original)(pair) };
    if pair == 0 {
        return result;
    }
    // SAFETY: the row's binding (`&row + 0x40`).
    let Some(n) = (unsafe { node(pair) }) else { return result };
    if !graphics_row(&n) {
        return result;
    }
    let title = result & 1 != 0;
    let enable = *ENABLE && ACTIVE.load(Ordering::Acquire);
    if say_once(2, n.item, u64::from(title)) {
        tracing::info!(
            "graphics menu: G{} row {}: 0x231fdd0 = {} (1 = locked){}",
            if enable { 2 } else { 0 },
            describe(&n),
            u8::from(title),
            if enable && title { ", made 0" } else { "" }
        );
    }
    if enable && title {
        return result & !0xff;
    }
    result
}

/// Whether block field `field` is locked now: the lock is in, the game is
/// in play and the field is on the title's restart list.
fn restart_locked_now(field: usize) -> bool {
    LOCK_LIVE.load(Ordering::Relaxed)
        && crate::framereset::field_at(field).is_some()
        && larp_gpu::frame_reset::in_play()
}

/// The block field a settings row is bound to: through the page's block
/// copy, else (the copy not yet known) by the row's label or getter.
///
/// # Safety
/// `row` is a settings row the title just updated, on its thread.
unsafe fn lock_field(row: usize, n: Option<&Node>) -> Option<usize> {
    // SAFETY: the caller's row; `row_field` checks its class first.
    if let Some(field) = unsafe { row_field(row) } {
        return Some(field);
    }
    let n = n?;
    n.label
        .and_then(|l| PAGE_ROWS.iter().find(|r| r.1 == l).map(|r| r.0))
        .or_else(|| UNLABELLED_ROWS.iter().find(|r| r.0 == n.getter).map(|r| r.1))
}

/// After the title's row state (`0x23a36d0`, here or from
/// `crate::mousesens`'s hook): a shown row bound to a field of the
/// restart list is made disabled while the game is in play
/// ([`RESTART_LOCK`]).
///
/// # Safety
/// `row` is a settings row the title just updated, on its thread.
pub(crate) unsafe fn row_state_after(row: usize) {
    if row == 0 || !LOCK_LIVE.load(Ordering::Relaxed) || !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    if !larp_gpu::frame_reset::in_play() {
        return;
    }
    let _timed = crate::memcheck::timed(crate::memcheck::Hook::GraphicsMenu);
    // SAFETY: the row the title just updated (its class checked by
    // `is_row` before any field is read or written; reads through
    // `crate::memcheck`).
    unsafe {
        if !is_row(row) {
            return;
        }
        let n = node(row + 0x40);
        let Some(field) = lock_field(row, n.as_ref()) else { return };
        let Some(listed) = crate::framereset::field_at(field) else { return };
        // 1 already disabled by the title's own condition, 2 hidden.
        if rd_u8(row + ROW_STATE_AT) != Some(0) {
            return;
        }
        ((row + ROW_STATE_AT) as *mut u8).write(1);
        ((row + ROW_TIP) as *mut u32).write(LOCK_TIP);
        if say_once(5, field, 0) {
            tracing::info!(
                "graphics menu: G2 row {} locked: the title's restart list (+{:#x}; a change would make the title's set ask for its frame reset while the game is in play)",
                n.as_ref().map_or_else(|| format!("+{field:#x}"), |n| label_text(n.label)),
                listed.at
            );
        }
    }
}

type RowStateFn = unsafe extern "C" fn(usize) -> u64;

/// In place of `0x23a36d0` when `crate::mousesens` did not hook it: the
/// title's row state, then [`row_state_after`].
unsafe extern "C" fn row_state_hook(row: usize) -> u64 {
    let original = ORIGINAL_ROW_STATE.load(Ordering::Acquire);
    // SAFETY: the detour stored the copy before the hook could be reached.
    let result = unsafe { std::mem::transmute::<usize, RowStateFn>(original)(row) };
    // SAFETY: the row the title just updated.
    unsafe { row_state_after(row) };
    result
}

/// Puts the restart lock in ([`RESTART_LOCK`]): the title's restart list
/// read from its compare, and the row state hooked (`crate::mousesens`'s
/// hook when it is in, else ours on the same entry).
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
unsafe fn install_restart_lock(base: usize) {
    use crate::mousesens::{ROW_STATE, ROW_STATE_CODE, ROW_STATE_PROLOGUE};
    // SAFETY: the caller's.
    if !unsafe { crate::framereset::read(base) } {
        return;
    }
    let hooked = if crate::mousesens::row_state_live() {
        "mouse sens's hook"
    } else if ROW_STATE + ROW_STATE_CODE.len() <= image_size(base)
        // SAFETY: the mapped image (size checked); code, read only.
        && unsafe { std::slice::from_raw_parts((base + ROW_STATE) as *const u8, ROW_STATE_CODE.len()) } == ROW_STATE_CODE
    {
        // SAFETY: the caller's promise; the prologue is whole instructions
        // without branches or RIP-relative operands (`crate::mousesens`).
        match unsafe {
            larp_loader::detour(base + ROW_STATE, &ROW_STATE_PROLOGUE, &[], row_state_hook as *const () as usize, &ORIGINAL_ROW_STATE)
        } {
            Ok(()) => "our hook",
            Err(e) => {
                tracing::warn!(error = %e, "graphics menu: G2 restart lock: the row state hook not placed: no row is locked");
                return;
            }
        }
    } else {
        tracing::warn!(
            at = format_args!("{:#x}", PREFERRED + ROW_STATE),
            "graphics menu: G2 restart lock: the row state is not build 1.0.2.1's code (or another hook holds it): no row is locked"
        );
        return;
    };
    LOCK_LIVE.store(true, Ordering::Release);
    tracing::info!(
        row_state = hooked,
        "graphics menu: G2 restart lock on: while the game is in play (the in-game tick runs) the rows bound to the title's restart list are shown disabled with a tip, and keep the title's value"
    );
}

/// A Graphics/advanced row's bound value, watched for changes (G3).
struct Watched {
    item: usize,
    label: Option<u32>,
    value_at: usize,
    /// The descriptor's type byte (`+0x1c`) and member offset (`+0x10`).
    kind: u8,
    member: usize,
    int_range: Option<(i32, i32)>,
    /// The settings block field the value mirrors (offset in the block).
    field: Option<usize>,
    last: Option<u32>,
}

/// Starts (or moves) the watch of a row's value.
///
/// # Safety
/// `pair` is the row's binding.
unsafe fn watch(n: &Node, pair: usize) {
    // SAFETY: the title's own arguments of this call (or the caller's promise)
    // and objects read out of them or of its image, read through
    // `crate::memcheck`'s checked copies, on the title's thread.
    unsafe {
        LAST_ROW_US.store(now_us(), Ordering::Relaxed);
        // The binding `{node, parent, value}` and the node's descriptor (checked reads).
        let value_at = rd_usize(pair + 0x10).unwrap_or(0);
        let desc = rd_usize(pair).filter(|&n| n != 0).and_then(|n| rd_usize(n + 8)).unwrap_or(0);
        let (kind, member) = if desc == 0 {
            (0, 0)
        } else {
            (rd_u8(desc + 0x1c).unwrap_or(0xff), rd_usize(desc + 0x10).unwrap_or(usize::MAX))
        };
        if value_at == 0 || value_at % 4 != 0 || is_extra_cell(value_at) {
            return;
        }
        // The page's rows are bound into a copy of the whole settings block: a
        // Graphics row (graphics part) gives where the copy starts.
        if let Some((a, _)) = n.category
            && a == GRAPHICS
            && kind != 0
            && member < GRAPHICS_PART_SIZE
        {
            let copy = value_at.wrapping_sub(GRAPHICS_PART + member);
            if BLOCK_COPY.swap(copy, Ordering::AcqRel) != copy {
                tracing::info!(
                    "graphics menu: G3 the page's rows are bound into a settings block copy at {copy:#x} (from {} member +{member:#x})",
                    label_text(n.label)
                );
            }
        }
        let copy = BLOCK_COPY.load(Ordering::Acquire);
        let field = (copy != 0 && value_at >= copy && value_at - copy < larp_game::settings::BLOCK_SIZE).then(|| value_at - copy);
        learn_texts(n, field);
        let now = read_u32(value_at);
        let mut list = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(w) = list.iter_mut().find(|w| w.item == n.item) {
            if w.value_at == value_at {
                return;
            }
            w.value_at = value_at;
            w.field = field;
            w.last = now;
        } else {
            list.push(Watched {
                item: n.item,
                label: n.label,
                value_at,
                kind,
                member,
                int_range: n.int_range,
                field,
                last: now,
            });
        }
        let watched = list.len();
        drop(list);
        WATCHING.store(true, Ordering::Release);
        tracing::info!(
            "graphics menu: G3 watching {} at {value_at:#x} (type {kind:#04x}, member +{member:#x}, block field {}, now {}; {}); {watched} rows watched",
            label_text(n.label),
            field.map_or("?".to_owned(), |f| format!("+{f:#x}{}", field_name(f))),
            now.map_or("unreadable".to_owned(), |v| format!("{} / {:#x}", v as i32, v)),
            where_is(value_at)
        );
    }
}

/// Whether an address lies in the settings manager's current block.
fn where_is(at: usize) -> String {
    let manager = MANAGER.load(Ordering::Relaxed);
    let current_at = CURRENT_AT.load(Ordering::Relaxed);
    if manager == 0 || current_at == usize::MAX {
        return "settings manager not seen yet".to_owned();
    }
    let block = manager + current_at;
    if (block..block + larp_game::settings::BLOCK_SIZE).contains(&at) {
        let off = at - block;
        format!("in the settings manager's current block at +{off:#x}{}", field_name(off))
    } else {
        format!("not in the settings manager's current block ({block:#x})")
    }
}

fn field_name(off: usize) -> String {
    use larp_game::settings::{SETTINGS, Target};
    SETTINGS
        .iter()
        .find(|s| matches!(s.target, Target::Field { at, .. } if at == off))
        .map_or(String::new(), |s| format!(" = {}", s.key))
}

/// Reads 4 bytes if the page is committed and readable, no guard page
/// (`crate::memcheck`: kept answers, the copy survives a page gone).
///
/// # Safety
/// `at`: title memory (or 0) that no Rust value owns
/// or borrows, of objects alive for the call (on the UI thread), as
/// `crate::memcheck::read` requires.
unsafe fn read_u32(at: usize) -> Option<u32> {
    // SAFETY: `at` as the caller promised (# Safety);
    // every other address is the title's image or an object read out of it,
    // read through `crate::memcheck`'s checked copies.
    unsafe {
        crate::memcheck::read::<u32>(at)
    }
}

/// Updates (every other frame) in a row the settings pages are closed: the
/// title's list of active contexts holds no cursor context
/// (`crate::contextprobe`, with `LARP_MENU_MAPPINGS=1`).
static CLOSED_UPDATES: AtomicU32 = AtomicU32::new(0);
/// The watch ends after this many such updates (~0.5 s at 60 fps).
const CLOSED_UPDATES_TO_STOP: u32 = 15;
/// When the title last asked about a Graphics/advanced row (`watch`, from
/// the rows' hook): rows asked about lately = a page is on screen, whatever
/// the contexts say.
static LAST_ROW_US: AtomicU64 = AtomicU64::new(0);
const ROWS_QUIET_US: u64 = 2_000_000;

fn now_us() -> u64 {
    static START: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);
    START.elapsed().as_micros() as u64
}

/// No row asked about in the last [`ROWS_QUIET_US`].
fn rows_quiet() -> bool {
    now_us().saturating_sub(LAST_ROW_US.load(Ordering::Relaxed)) >= ROWS_QUIET_US
}

/// Whether the settings pages are closed for good: no cursor context for
/// [`CLOSED_UPDATES_TO_STOP`] updates. Unknown (the list is not read) =
/// open: the watch stays, as before.
fn pages_closed() -> bool {
    match crate::contextprobe::cursor_context_listed() {
        Some(false) => CLOSED_UPDATES.fetch_add(1, Ordering::Relaxed) + 1 >= CLOSED_UPDATES_TO_STOP,
        Some(true) | None => {
            CLOSED_UPDATES.store(0, Ordering::Relaxed);
            false
        }
    }
}

/// The settings pages closed: the rows' values are no longer read (each
/// read costs a check of title memory every other frame); the rows the
/// title shows again are watched again (`watch`, from the rows' hook), from
/// their value then.
fn stop_watching() {
    let rows = {
        let mut list = WATCH.lock().unwrap_or_else(|e| e.into_inner());
        let rows = list.len();
        list.clear();
        rows
    };
    WATCHING.store(false, Ordering::Release);
    CLOSED_UPDATES.store(0, Ordering::Relaxed);
    tracing::info!(
        rows,
        frame = larp_gpu::frame::current(),
        "graphics menu: G3 the settings pages closed: the watch of the rows ends (the rows shown again are watched again)"
    );
}

/// Each frame, at the entry of the settings manager's update condition
/// (`crate::settings::asking`): the watched values are compared (every
/// other frame), changes logged and (G3 bridge) given to the layer.
pub(crate) fn frame(manager: usize) {
    // SAFETY: every address here is the title's image or an object read out
    // of it (its globals, its live UI objects), read through
    // `crate::memcheck`'s checked copies; no Rust value owns that memory.
    unsafe {
        if !ACTIVE.load(Ordering::Relaxed) {
            return;
        }
        MANAGER.store(manager, Ordering::Relaxed);
        if FRAMES.fetch_add(1, Ordering::Relaxed) % 2 != 0 {
            return;
        }
        let _timed = crate::memcheck::timed(crate::memcheck::Hook::GraphicsMenu);
        extra_frame();
        if !WATCHING.load(Ordering::Acquire) {
            return;
        }
        // The last comparison runs before the watch ends (a change made just
        // before the page closed still reaches the layer).
        let closing = pages_closed() && rows_quiet();
        let Ok(mut list) = WATCH.try_lock() else { return };
        let mut changes = Vec::new();
        for w in list.iter_mut() {
            let now = read_u32(w.value_at);
            if now.is_some() && w.last.is_some() && now != w.last {
                changes.push((w.label, w.value_at, w.kind, w.member, w.int_range, w.field, w.last.unwrap_or(0), now.unwrap_or(0)));
            }
            if now.is_some() {
                w.last = now;
            }
        }
        drop(list);
        for (label, at, kind, member, range, field, was, now) in changes {
            let k = known(label);
            let float = k.is_some_and(|k| k.float) || kind == 0x07;
            let show = |v: u32| if float { format!("{}", f32::from_bits(v)) } else { format!("{}", v as i32) };
            tracing::info!(
                "graphics menu: G3 the page changed {}: {} -> {} (raw {was:#x} -> {now:#x}, type {kind:#04x}, member +{member:#x}, block field {}; value at {at:#x}, {})",
                label_text(label),
                show(was),
                show(now),
                field.map_or("?".to_owned(), |f| format!("+{f:#x}{}", field_name(f))),
                where_is(at)
            );
            bridge(k, label, range, field, kind, now);
        }
        if closing {
            stop_watching();
        }
    }
}

/// Gives a row's new value to the layer's option for it (G3 bridge): the
/// option `KNOWN` names, else the option of the row's block field.
fn bridge(k: Option<&Known>, label: Option<u32>, range: Option<(i32, i32)>, field: Option<usize>, kind: u8, raw: u32) {
    use larp_game::settings::{Kind, SETTINGS, Target};
    let name = label_text(label);
    // The video and texture rows (`crate::videooptions`) apply their own way.
    if let Some(at) = field
        && let Some(said) = crate::videooptions::field_changed(at, raw)
    {
        tracing::info!("graphics menu: G3 {name} (+{at:#x}) = {raw}: video options: {said}");
        return;
    }
    let by_field = field.and_then(|at| {
        SETTINGS.iter().find_map(|s| match s.target {
            Target::Field { at: f, kind } if f == at => Some((s.key, kind)),
            _ => None,
        })
    });
    let (key, value) = match (k.and_then(|k| k.larp), by_field) {
        // GFX_FSR's FidelityFX quality mode -> the layer's upscaler scale.
        (Some("upscaler_mode"), _) => match [1.0, 2.0 / 3.0, 0.58, 0.5, 1.0 / 3.0].get(raw as usize) {
            Some(&scale) => ("upscaler_mode", scale),
            None => {
                tracing::info!("graphics menu: G3 {name}: mode {raw} has no upscaler scale of the layer: only logged");
                return;
            }
        },
        (Some(key), _) => (key, f64::from(raw as i32)),
        (None, Some((key, kind))) => (
            key,
            match kind {
                Kind::Bool => f64::from(raw & 0xff),
                Kind::U32 => f64::from(raw),
                Kind::I32 => f64::from(raw as i32),
                Kind::F32 => f64::from(f32::from_bits(raw)),
            },
        ),
        (None, None) => {
            tracing::info!(
                "graphics menu: G3 {name}: no option of the layer for block field {}: only logged",
                field.map_or("?".to_owned(), |f| format!("+{f:#x}"))
            );
            return;
        }
    };
    if kind != 0x07
        && let Some((lo, hi)) = range
        && !(lo..=hi).contains(&(raw as i32))
    {
        tracing::warn!("graphics menu: G3 {name}: {} outside the row's {lo}..{hi}: not given", raw as i32);
        return;
    }
    if !value.is_finite() {
        tracing::warn!("graphics menu: G3 {name}: {raw:#x} is not a number: not given");
        return;
    }
    if !*BRIDGE {
        tracing::info!(
            "graphics menu: G3 {name} = {value}: bridge off (LARP_GRAPHICS_MENU=log or LARP_GRAPHICS_MENU_BRIDGE=0); the layer's {key} not changed"
        );
        return;
    }
    let said = crate::settings::change_from_title_menu(key, value);
    tracing::info!("graphics menu: G3 bridge {name} = {value} -> the layer's {key}: {said}");
}

// ---------------------------------------------------------------------------
// G3: the settings blocks the title applies.
// ---------------------------------------------------------------------------

/// The settings manager's current block offset (`crate::settings::hooked`).
pub(crate) fn settings_hooked(current_at: usize) {
    CURRENT_AT.store(current_at, Ordering::Relaxed);
}

/// At the entry of `frame_settings_mgr_apply`, before the layer's values go
/// in: the fields that differ from the block applied before.
///
/// # Safety
/// `block` is the title's settings block, `BLOCK_SIZE` bytes.
pub(crate) unsafe fn applying(block: *const u8) {
    use larp_game::settings::{BLOCK_SIZE, Kind, SETTINGS, Target};
    if !ACTIVE.load(Ordering::Relaxed) || block.is_null() {
        return;
    }
    // SAFETY: the caller's block.
    let now = unsafe { std::slice::from_raw_parts(block, BLOCK_SIZE) }.to_vec();
    let apply = APPLIES.fetch_add(1, Ordering::Relaxed) + 1;
    let mut last = LAST_BLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(before) = last.replace(now.clone()) else {
        tracing::info!(apply, "graphics menu: G3 first settings block seen (kept to compare the next ones)");
        return;
    };
    drop(last);
    let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().expect("four bytes"));
    let mut diffs = Vec::new();
    for at in (0..BLOCK_SIZE).step_by(4) {
        if before[at..at + 4] == now[at..at + 4] {
            continue;
        }
        let named: Vec<String> = SETTINGS
            .iter()
            .filter_map(|s| match s.target {
                Target::Field { at: f, kind } if (at..at + 4).contains(&f) => {
                    let show = |b: &[u8]| match kind {
                        Kind::Bool => format!("{}", b[f]),
                        Kind::U32 => format!("{}", word(b, f)),
                        Kind::I32 => format!("{}", word(b, f) as i32),
                        Kind::F32 => format!("{}", f32::from_bits(word(b, f))),
                    };
                    Some(format!("+{f:#x} {} {} -> {}", s.key, show(&before), show(&now)))
                }
                _ => None,
            })
            .collect();
        if named.is_empty() {
            diffs.push(format!("+{at:#x} {:#x} -> {:#x}", word(&before, at), word(&now, at)));
        } else {
            diffs.extend(named);
        }
    }
    if diffs.is_empty() {
        tracing::info!(apply, "graphics menu: G3 settings block applied: no field changed");
    } else {
        tracing::info!(
            apply,
            "graphics menu: G3 settings block applied, {} fields changed: {}",
            diffs.len(),
            diffs.join("; ")
        );
    }
}

// ---------------------------------------------------------------------------
// Install.
// ---------------------------------------------------------------------------

fn image_size(base: usize) -> usize {
    // SAFETY: a mapped image keeps its headers.
    unsafe {
        let nt = base + ((base + 0x3c) as *const u32).read_unaligned() as usize;
        ((nt + 0x50) as *const u32).read_unaligned() as usize
    }
}

/// The code at `rva` is build 1.0.2.1's `expected`, as other modules may
/// have left it: a detour of `larp_loader::detour` at the start (`E9 rel32`
/// then `CC` over the rest of the displaced instructions, at most 19
/// bytes), or a direct call (`E8 rel32`) whose target a call-site patch
/// changed. Every other byte must be the build's. So the check does not
/// depend on the order the modules are installed in.
fn bytes_match(base: usize, rva: usize, expected: &[u8]) -> bool {
    if rva.saturating_add(expected.len()) > image_size(base) {
        return false;
    }
    // SAFETY: inside the mapped image, whose headers gave its size.
    let actual = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) };
    if actual == expected {
        return true;
    }
    let detoured = actual[0] == 0xe9 && expected[0] != 0xe9;
    let mut i = 0;
    while i < expected.len() {
        let (a, e) = (actual[i], expected[i]);
        if a == e {
            // A direct call kept, its target maybe changed.
            if e == 0xe8 && i + 5 <= expected.len() && !(detoured && i < 19) {
                i += 5;
                continue;
            }
            i += 1;
            continue;
        }
        let in_detour = detoured && (i < 5 || (i < 19 && a == 0xcc));
        if !in_detour {
            return false;
        }
        i += 1;
    }
    true
}

/// Places the common text service (the hook on the title's text lookup
/// `0x37580d0`), once, if the code is build 1.0.2.1's: keys no text database
/// has get the words of the registered providers (`register_text_provider`)
/// and of the Graphics page. The mouse sensitivity rows' texts
/// (`crate::mousesens`) are a provider of their own.
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install_text_service(base: usize) -> bool {
    if TEXT_SERVICE.load(Ordering::Acquire) {
        return true;
    }
    let checks: [(&str, usize, &[u8]); 2] = [
        ("37580d0 (text lookup)", TEXT_LOOKUP, &TEXT_LOOKUP_CODE),
        ("c3f5f0 (its call by a text object)", TEXT_LOOKUP_CALLER, &TEXT_LOOKUP_CALLER_CODE),
    ];
    if let Some(&(what, rva, _)) = checks.iter().find(|&&(_, rva, code)| !bytes_match(base, rva, code)) {
        tracing::warn!(
            at = format_args!("{:#x}", PREFERRED + rva),
            function = what,
            "text service: not build 1.0.2.1's code: no hook (the missing texts stay missing)"
        );
        return false;
    }
    if BASE.load(Ordering::Acquire) == 0 {
        BASE.store(base, Ordering::Release);
    }
    register_text_provider(crate::mousesens::own_text);
    // SAFETY: the caller's promise; the prologue is whole instructions
    // without branches or RIP-relative operands at the function's entry.
    match unsafe {
        larp_loader::detour(
            base + TEXT_LOOKUP,
            &TEXT_LOOKUP_PROLOGUE,
            &[],
            text_lookup_hook as *const () as usize,
            &ORIGINAL_TEXT,
        )
    } {
        Ok(()) => {
            TEXT_SERVICE.store(true, Ordering::Release);
            tracing::info!(
                at = format_args!("{:#x}", PREFERRED + TEXT_LOOKUP),
                "text service: hook placed on the title's text lookup (keys no database has get the providers' words)"
            );
            true
        }
        Err(e) => {
            tracing::warn!(error = %e, "text service: hook not placed");
            false
        }
    }
}

/// Places the hooks when `LARP_GRAPHICS_MENU` is `log` or `1` and every
/// function and reference used is build 1.0.2.1's.
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(base: usize) {
    let mode = *MODE;
    if mode == Mode::Off {
        // The text service still serves the mouse sensitivity rows.
        if crate::mouselook::requested() {
            // SAFETY: the caller's.
            unsafe { install_text_service(base) };
        }
        return;
    }
    let checks: [(&str, usize, &[u8]); 26] = [
        ("23a5590 (register the tabs)", REGISTER_ALL, &REGISTER_ALL_CODE),
        ("23a5790 (register a tab)", REGISTER_ONE, &REGISTER_ONE_CODE),
        ("239d470 (build a list)", BUILD_LIST, &BUILD_LIST_CODE),
        ("239d5f1 (its filter)", BUILD_LIST_FILTER_REF, &BUILD_LIST_FILTER_REF_CODE),
        ("239deb0 (the filter)", FILTER, &FILTER_CODE),
        ("239deed (section type id)", FILTER_SECTION_REF, &FILTER_SECTION_REF_CODE),
        ("239df58 (category type id)", FILTER_CATEGORY_REF, &FILTER_CATEGORY_REF_CODE),
        ("231f950 (not disabled)", NOT_DISABLED, &NOT_DISABLED_CODE),
        ("231f971 (its tail, 5368 type id)", NOT_DISABLED_TAIL, &NOT_DISABLED_TAIL_CODE),
        ("231fdd0 (locked)", LOCKED, &LOCKED_CODE),
        ("23a3878 (CanRestoreDefault of row + 0x40)", ENABLED_CALLER, &ENABLED_CALLER_CODE),
        ("23a4e42 (label type id)", LABEL_REF, &LABEL_REF_CODE),
        ("23a358a (integer min type id)", INT_MIN_REF, &INT_MIN_REF_CODE),
        ("23a35cf (integer max type id)", INT_MAX_REF, &INT_MAX_REF_CODE),
        ("37580d0 (text lookup)", TEXT_LOOKUP, &TEXT_LOOKUP_CODE),
        ("c3f5f0 (its call by a text object)", TEXT_LOOKUP_CALLER, &TEXT_LOOKUP_CALLER_CODE),
        ("23a4e10 (fill a row)", ROW_INIT, &ROW_INIT_CODE),
        ("23a4e7b (description type id)", DESC_REF, &DESC_REF_CODE),
        ("23ad150 (open on the first tab)", SELECT_FIRST, &SELECT_FIRST_CODE),
        ("22cd730 (set the tab index)", SET_TAB_INDEX, &SET_TAB_INDEX_CODE),
        ("239d1b0 (build the current tab)", BUILD_TAB, &BUILD_TAB_CODE),
        ("239e0a0 (sort the sections)", SECTIONS, &SECTIONS_CODE),
        ("239d631 (its call after the walk)", SECTIONS_CALL, &SECTIONS_CALL_CODE),
        ("23a1057 (the row factory, after its prologue)", ROW_MAKE + 7, &ROW_MAKE_CODE),
        ("239dfff (its call by the filter)", ROW_MAKE_CALL, &ROW_MAKE_CALL_CODE),
        ("22be480 (grow a row array)", GROW, &GROW_CODE),
    ];
    if let Some(&(what, rva, _)) = checks.iter().find(|&&(_, rva, code)| !bytes_match(base, rva, code)) {
        tracing::warn!(
            at = format_args!("{:#x}", PREFERRED + rva),
            function = what,
            "graphics menu: not build 1.0.2.1's code: no hooks (LARP_GRAPHICS_MENU ignored)"
        );
        return;
    }
    if [TYPE_CATEGORY, TYPE_SECTION, TYPE_LABEL, TYPE_DESC, TYPE_DISABLED, TYPE_INT_MIN, TYPE_INT_MAX]
        .iter()
        .any(|&cell| cell + 4 > image_size(base))
    {
        tracing::warn!("graphics menu: the image is too small for build 1.0.2.1: no hooks");
        return;
    }
    BASE.store(base, Ordering::Release);
    LazyLock::force(&TAB);
    LazyLock::force(&ENABLE);
    LazyLock::force(&BRIDGE);
    LazyLock::force(&FIRST);
    LazyLock::force(&START_GRAPHICS);
    LazyLock::force(&TEXT);
    LazyLock::force(&ORDER_ON);
    LazyLock::force(&RESTART_LOCK);

    let hooks: [(&str, usize, &[u8], usize, &AtomicUsize); 9] = [
        ("23a5790 (register a tab)", REGISTER_ONE, &REGISTER_ONE_PROLOGUE, register_one_hook as *const () as usize, &ORIGINAL_REGISTER_ONE),
        ("239d470 (build a list)", BUILD_LIST, &BUILD_LIST_PROLOGUE, build_list_hook as *const () as usize, &ORIGINAL_BUILD_LIST),
        ("239deb0 (the filter)", FILTER, &FILTER_PROLOGUE, filter_hook as *const () as usize, &ORIGINAL_FILTER),
        ("231f950 (not disabled)", NOT_DISABLED, &NOT_DISABLED_PROLOGUE, not_disabled_hook as *const () as usize, &ORIGINAL_NOT_DISABLED),
        ("231fdd0 (locked)", LOCKED, &LOCKED_PROLOGUE, locked_hook as *const () as usize, &ORIGINAL_LOCKED),
        ("23a4e10 (fill a row)", ROW_INIT, &ROW_INIT_PROLOGUE, row_init_hook as *const () as usize, &ORIGINAL_ROW_INIT),
        ("23ad150 (open on the first tab)", SELECT_FIRST, &SELECT_FIRST_PROLOGUE, select_first_hook as *const () as usize, &ORIGINAL_SELECT_FIRST),
        ("239e0a0 (sort the sections)", SECTIONS, &SECTIONS_PROLOGUE, sections_hook as *const () as usize, &ORIGINAL_SECTIONS),
        ("23a5590 (register the tabs)", REGISTER_ALL, &REGISTER_ALL_PROLOGUE, register_all_hook as *const () as usize, &ORIGINAL_REGISTER_ALL),
    ];
    for (what, rva, prologue, hook, original) in hooks {
        // SAFETY: the caller's promise; each prologue is whole instructions
        // without branches or RIP-relative operands at the function's entry,
        // and no branch of the function lands inside it (read in 1.0.2.1).
        match unsafe { larp_loader::detour(base + rva, prologue, &[], hook, original) } {
            Ok(()) => tracing::info!(at = format_args!("{:#x}", PREFERRED + rva), function = what, "graphics menu: hook placed"),
            Err(e) => {
                // Stop here: the ones placed before only log (what changes
                // the title waits for every hook to be in).
                tracing::warn!(function = what, error = %e, "graphics menu: hook not placed: the rest left out");
                return;
            }
        }
    }
    // SAFETY: the caller's.
    if !unsafe { install_text_service(base) } {
        tracing::warn!("graphics menu: no text service: the page's missing texts stay missing");
    }
    ACTIVE.store(true, Ordering::Release);
    if *RESTART_LOCK {
        // SAFETY: the caller's (mapped image, no title thread yet).
        unsafe { install_restart_lock(base) };
    }
    tracing::info!(
        mode = ?mode,
        tab = *TAB,
        enable = *ENABLE,
        bridge = *BRIDGE,
        first = *FIRST,
        text = *TEXT,
        "graphics menu: on (G0 log{}{}{}{}{}; G3 block diff and value watch)",
        if *TAB { if *FIRST { ", G1 Graphics tab first" } else { ", G1 Graphics tab last" } } else { "" },
        if *TEXT { ", T missing texts reinserted" } else { "" },
        if *ORDER_ON { ", O rows in RDR2's order" } else { "" },
        if *ENABLE { ", G2 CanRestoreDefault forced (measure)" } else { "" },
        if *BRIDGE { ", G3 bridge to the layer's options" } else { "" }
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_words_by_the_titles_keys() {
        let mut keys = std::collections::HashSet::new();
        for t in OWN_ROW_TEXTS {
            assert!(keys.insert(t.0), "key {:#010x} twice", t.0);
            assert!(!t.1.trim().is_empty() && !t.2.trim().is_empty(), "key {:#010x} without words", t.0);
        }
        // Keys measured on the page (`play-nativo.log`, `items.txt`).
        assert_eq!(own_row_text(0x78f7_6acc), Some(("Texture Quality", "Qualidade das texturas")));
        assert_eq!(own_row_text(0x24cb_1f6c), Some(("Water Reflection Quality", "Qualidade dos reflexos na água")));
        assert_eq!(own_row_text(0x75c7_0485), Some(("Near Volumetric Resolution", "Resolução volumétrica de perto")));
        assert!(own_row_text(0x0b25_dfcf).is_none(), "GFX_FSR is the title's key, with words in FIELD_TEXTS");
        // A description for every label: (`X`, `X_DESC`) in pairs, a sentence each.
        for pair in OWN_ROW_TEXTS.chunks(2) {
            assert_ne!(pair[0].1, pair[1].1, "label {:#010x} and its description", pair[0].0);
            for w in [pair[1].1, pair[1].2] {
                assert!(w.ends_with('.'), "{w:?}");
            }
        }
    }

    /// The words of a text in a language, the layer's catalogue read from
    /// the locale files (`Text::Label`/`About`), without the global
    /// language switch.
    fn words_in(t: &Text, pt: bool) -> String {
        const PT: &str = include_str!("../../../locales/pt-BR.json");
        const EN: &str = include_str!("../../../locales/en.json");
        let catalogue = |id: String| {
            let file = if pt { PT } else { EN };
            let at = format!("\"{id}\": \"");
            file.find(&at).map(|i| file[i + at.len()..].split('"').next().unwrap_or_default().to_owned())
        };
        match t {
            Text::Own(en, p) => if pt { p.clone() } else { en.clone() },
            Text::Label(key) => catalogue(format!("setting.{key}.label")).unwrap_or_default(),
            Text::About(key) => catalogue(format!("setting.{key}.about")).unwrap_or_default(),
            Text::Static(w) => (*w).to_owned(),
        }
    }

    #[test]
    fn every_row_has_words_in_both_languages() {
        let check = |what: String, t: Option<Text>| {
            let t = t.unwrap_or_else(|| panic!("{what}: no text"));
            for pt in [false, true] {
                let w = words_in(&t, pt);
                assert!(!w.trim().is_empty(), "{what}: empty in {}", if pt { "pt-BR" } else { "en" });
                assert!(!w.contains("+0x"), "{what}: {w:?}");
            }
        };
        for &(field, label, desc) in &PAGE_ROWS {
            let words = |key: u32| own_row_text(key).map(|(en, pt)| Text::Own(en.into(), pt.into())).or_else(|| page_text(key));
            check(format!("label {label:#010x} (+{field:#x})"), words(label));
            let desc = if desc == 0 { own_desc_key(field) } else { desc };
            check(format!("description {desc:#010x} (+{field:#x})"), words(desc));
        }
        for &(_, field) in &UNLABELLED_ROWS {
            check(format!("label of +{field:#x}"), page_text(own_label_key(field)));
            check(format!("description of +{field:#x}"), page_text(own_desc_key(field)));
        }
        // Our keys as the page measured them.
        assert_eq!(own_label_key(0x564), 0x8f30_ce45);
        assert_eq!(own_label_key(0x5f4), 0x2395_ae5c);
        assert_eq!(own_desc_key(0x5f4), 0xb97a_1bb1);
        assert_eq!(joaat("rtDynamicShadows"), 0x8ef0_e277);
    }

    #[test]
    fn no_inner_details_in_the_words() {
        let all = OWN_ROW_TEXTS
            .iter()
            .flat_map(|t| [t.1, t.2])
            .chain(FIELD_TEXTS.iter().flat_map(|t| [t.1, t.2, t.3, t.4]));
        for w in all {
            for bad in ["RDR2", "larp", "+0x", "swap chain", "cadeia de troca", "na hora", "At once"] {
                assert!(!w.contains(bad), "{w:?} says {bad:?}");
            }
        }
    }

    #[test]
    fn page_rows_on_the_restart_list_are_the_ones_locked_in_play() {
        let list = crate::framereset::parse_compare(&crate::framereset::COMPARE_CODE, 0x450).expect("1.0.2.1's compare");
        let listed = |at: usize| list.iter().any(|f| (f.at..f.at + f.size).contains(&at));
        let locked: Vec<usize> = PAGE_ROWS.iter().map(|r| r.0).filter(|&at| listed(at)).collect();
        assert_eq!(locked.len(), 29, "{locked:x?}");
        // The fields of the two crashes, and the video rows that write the block.
        for at in [0x664, 0x5ac, 0x5e0, 0x578, 0x598, 0x5e4, 0x5fc, 0x498, 0x65c, 0x648, 0x594] {
            assert!(locked.contains(&at), "+{at:#x} locked");
        }
        // Applied at once by the title: never locked.
        for at in [0x584, 0x500, 0x514, 0x518, 0x5c8, 0x4d4, 0x4ac] {
            assert!(!locked.contains(&at), "+{at:#x} free");
        }
    }

    #[test]
    fn the_lock_tip_is_our_own_key_with_words_in_every_language() {
        let others = OWN_TEXTS
            .iter()
            .map(|t| t.0)
            .chain(OWN_ROW_TEXTS.iter().map(|t| t.0))
            .chain(PAGE_ROWS.iter().flat_map(|r| [r.1, r.2]));
        for key in others {
            assert_ne!(key, LOCK_TIP);
        }
        for (tag, text) in [
            ("en", include_str!("../../../locales/en.json")),
            ("pt-BR", include_str!("../../../locales/pt-BR.json")),
            ("de", include_str!("../../../locales/de.json")),
            ("es", include_str!("../../../locales/es.json")),
            ("fr", include_str!("../../../locales/fr.json")),
            ("pl", include_str!("../../../locales/pl.json")),
            ("ru", include_str!("../../../locales/ru.json")),
            ("tr", include_str!("../../../locales/tr.json")),
            ("zh-CN", include_str!("../../../locales/zh-CN.json")),
            ("zh-TW", include_str!("../../../locales/zh-TW.json")),
        ] {
            assert!(text.contains("\"menu.graphics.restart_locked\""), "{tag}");
            assert!(text.contains("\"setting.start_reason.in_play\""), "{tag}");
        }
        assert!(!lock_tip_words().is_empty());
    }
}
