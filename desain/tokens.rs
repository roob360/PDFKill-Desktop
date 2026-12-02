//! Token desain PDFKill (Rust UI). Warna: RGBA tanpa premultiply.
//! Di egui: `Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])`.

pub type Rgba = [u8; 4];

#[derive(Clone, Copy)]
pub struct Theme {
    pub canvas: Rgba,
    pub surface: Rgba,
    pub surface_2: Rgba,
    pub line: Rgba,
    pub text: Rgba,
    pub text_2: Rgba,
    pub hover: Rgba,
    pub accent: Rgba,
    pub accent_soft: Rgba,
    pub on_accent: Rgba,
    pub danger: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
    pub info: Rgba,
    pub paper: Rgba,
    pub ink: Rgba,
    pub scrim: Rgba,
}

pub const LIGHT: Theme = Theme {
    canvas: [238, 236, 232, 255],
    surface: [255, 255, 255, 255],
    surface_2: [247, 246, 243, 255],
    line: [26, 24, 20, 26],
    text: [27, 26, 23, 255],
    text_2: [109, 106, 98, 255],
    hover: [26, 24, 20, 13],
    accent: [37, 99, 235, 255],
    accent_soft: [37, 99, 235, 24],
    on_accent: [254, 254, 254, 255],
    danger: [198, 42, 47, 255],
    success: [43, 154, 102, 255],
    warning: [217, 130, 43, 255],
    info: [47, 127, 134, 255],
    paper: [255, 255, 255, 255],
    ink: [51, 49, 44, 255],
    scrim: [27, 26, 23, 82],
};

pub const DARK: Theme = Theme {
    canvas: [18, 18, 17, 255],
    surface: [29, 29, 27, 255],
    surface_2: [38, 38, 36, 255],
    line: [255, 255, 255, 23],
    text: [244, 243, 239, 255],
    text_2: [165, 162, 153, 255],
    hover: [255, 255, 255, 18],
    accent: [110, 160, 255, 255],
    accent_soft: [110, 160, 255, 40],
    on_accent: [18, 19, 26, 255],
    danger: [255, 99, 105, 255],
    success: [76, 195, 138, 255],
    warning: [245, 166, 35, 255],
    info: [91, 192, 200, 255],
    paper: [255, 255, 255, 255],
    ink: [51, 49, 44, 255],
    scrim: [0, 0, 0, 153],
};

pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_6: f32 = 24.0;
pub const SPACE_8: f32 = 32.0;
pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS_MD: f32 = 10.0;
pub const RADIUS_LG: f32 = 14.0;
pub const CONTROL_SM: f32 = 24.0;
pub const CONTROL_MD: f32 = 32.0;
pub const CONTROL_LG: f32 = 40.0;
pub const TITLEBAR: f32 = 44.0;
/// Ikon: 20 x 20.
pub const ICON: f32 = 20.0;

pub const FONT_DISPLAY: f32 = 28.0;
pub const FONT_TITLE: f32 = 18.0;
pub const FONT_HEADING: f32 = 13.0;
pub const FONT_BODY: f32 = 13.0;
pub const FONT_LABEL: f32 = 12.0;
pub const FONT_CAPTION: f32 = 11.0;

pub const RADIUS_CONTROL: f32 = 8.0;
pub const RADIUS_MENU: f32 = 12.0;
pub const RADIUS_PILL: f32 = 20.0;
