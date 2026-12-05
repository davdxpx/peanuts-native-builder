// Developed by @davdxpx
//! The pictures of every page in docs/rust-preview/, drawn offscreen with Slint's software renderer: the screen is never touched.
//!
//! cargo run -p pnb-app --example pictures --features pictures -- [the folder to write to]

use pnb_app::{App, Folder, Kit, Kits, Look, MainWindow, SavesSummary, Watched};
use slint::platform::software_renderer::{
    MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType, TargetPixel,
};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, ModelRc, PhysicalSize, VecModel};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

struct Offscreen {
    window: Rc<MinimalSoftwareWindow>,
    clock: Rc<Cell<Duration>>,
}

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.clock.get()
    }
}

/// What the pictures show: a builder with a few kits, two watched folders and some save backups.
fn sample(ui: &MainWindow) {
    ui.global::<App>().set_builder_version("1.3.0".into());
    ui.global::<SavesSummary>()
        .set_words("17.5 MB · 7 backups of 3 games".into());
    let folders = [
        ("C:\\Users\\Player\\Downloads", "3 game files"),
        ("D:\\Games\\Switch", "12 game files"),
    ]
    .map(|(path, words)| Folder {
        path: path.into(),
        words: words.into(),
    });
    ui.global::<Watched>()
        .set_folders(ModelRc::new(VecModel::from(folders.to_vec())));
    let kits = ui.global::<Kits>();
    kits.set_asked(true);
    kits.set_allowed(true);
    kits.set_packer_size("108 MB".into());
    kits.set_packer_notes("Peanuts Native 0.1.12".into());
    let rows = [
        (
            "0100000000010000",
            "Super Mario Odyssey",
            "312 KB",
            "Shaders for 1.3.0",
        ),
        (
            "01006A800016E000",
            "Super Smash Bros. Ultimate",
            "286 KB",
            "",
        ),
    ]
    .map(|(id, name, size, notes)| Kit {
        id: id.into(),
        name: name.into(),
        size: size.into(),
        notes: notes.into(),
    });
    kits.set_kits(ModelRc::new(VecModel::from(rows.to_vec())));
    kits.set_kits_size("598 KB".into());
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("docs/rust-preview"));
    std::fs::create_dir_all(&out).expect("the pictures' folder");
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let clock = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(Offscreen {
        window: window.clone(),
        clock: clock.clone(),
    }))
    .expect("one platform");

    // no settings file: the defaults, as on a first start
    let ui = pnb_app::window(&std::env::temp_dir().join("pnb-pictures-settings.json"))
        .expect("the window");
    sample(&ui);
    ui.show().expect("shown offscreen");

    for (page, dark) in [("settings", false), ("settings", true)] {
        ui.global::<App>().set_page(page.into());
        ui.global::<Look>().set_dark(dark);
        let name = format!("builder-{page}{}", if dark { "-dark" } else { "" });
        for (suffix, w, h) in [("", 1440, 900), ("-900", 900, 860), ("-tall", 1440, 1500)] {
            if suffix == "-tall" && page != "settings" {
                continue;
            }
            draw(
                &window,
                &clock,
                w,
                h,
                &out.join(format!("{name}{suffix}.png")),
            );
        }
    }
}

/// Lets every move and fade finish, then draws the window at w × h and writes it.
fn draw(window: &MinimalSoftwareWindow, clock: &Cell<Duration>, w: u32, h: u32, path: &Path) {
    window.set_size(PhysicalSize::new(w, h));
    for _ in 0..3 {
        clock.set(clock.get() + Duration::from_secs(2));
        slint::platform::update_timers_and_animations();
    }
    window.request_redraw();
    let mut pixels = vec![PremultipliedRgbaColor::background(); (w * h) as usize];
    window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, w as usize);
    });
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(path).expect("the picture")),
        w,
        h,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [p.red, p.green, p.blue, p.alpha])
        .collect();
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&rgba))
        .expect("the picture is written");
    println!("{}", path.display());
}
