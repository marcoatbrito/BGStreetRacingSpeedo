use super::*;
const LIME: Rgb = [0.78, 1., 0.24];
const MUTED: Rgb = [0.66, 0.72, 0.81];
const PANEL: Rgb = [0.055, 0.073, 0.11];
const TRACK: Rgb = [0.17, 0.21, 0.28];
pub(super) fn pulse(
    buf: &mut [u8],
    dims: (u32, u32),
    speed: u32,
    gear: &str,
    rpm: f32,
    nos: f32,
    boost: f32,
    unit: &str,
) {
    buf.fill(0);
    let c = &mut Canvas::new(buf, dims.0 as i32, dims.1 as i32);
    c.scale = dims.0 as f32 / W as f32;
    c.rrect((2., 2.), (478., 202.), 20., INK, 0.91, None);
    c.rrect((2., 2.), (478., 202.), 20., WHITE, 0.19, Some(1.5));
    for i in 0..40 {
        let x = 19. + 11. * i as f32;
        let col = if i >= 32 { RED } else { LIME };
        c.polygon_alpha(
            &[(x, 44.), (x + 6., 19.), (x + 14., 19.), (x + 8., 44.)],
            col,
            if rpm > i as f32 * 250. { 1. } else { 0.18 },
        );
    }
    c.text(
        &[(&format!("{:03}", speed.min(999)), WHITE)],
        118.,
        65.,
        5.25,
        0.12,
    );
    c.text(&[(unit, LIME)], 261., 120., 1.45, 0.);
    c.text(
        &[(&format!("{:04} RPM", rpm.round() as u32), MUTED)],
        288.,
        75.,
        1.0,
        0.,
    );
    c.rrect((352., 61.), (456., 147.), 13., LIME, 1., None);
    c.text(
        &[(gear, INK)],
        404.,
        77.,
        if gear.len() > 1 { 3.5 } else { 4. },
        0.,
    );
    for (x, name, value, col) in [(23., "N2O", nos, ICE), (250., "BOOST", boost, LIME)] {
        if name == "N2O" {
            nitro_icon(c, x + 3., 174.);
        }
        c.text(
            &[(name, WHITE)],
            x + if name == "N2O" { 36. } else { 29. },
            168.,
            if name == "BOOST" { 0.84 } else { 0.93 },
            0.,
        );
        c.rrect((x + 69., 170.), (x + 205., 179.), 4., TRACK, 1., None);
        if value > 0.01 {
            c.rrect(
                (x + 69., 170.),
                (x + 69. + 136. * value, 179.),
                (68. * value).min(4.),
                col,
                1.,
                None,
            );
        }
    }
}
pub(super) fn dimensions(sw: u32, sh: u32) -> (u32, u32) {
    (
        (sw as f32 * 900. / sh.max(1) as f32)
            .round()
            .clamp(420., 3200.) as u32,
        900,
    )
}
pub(super) fn compose(out: &mut Vec<u8>, src: &[u8], l: Layout, sw: u32, sh: u32) -> (u32, u32) {
    let (w, h) = dimensions(sw, sh);
    out.resize((w * h * 4) as usize, 0);
    out.fill(0);
    let (dw, dh, x, y) = l.rect(w, h);
    for j in 0..dh {
        let start = (j * dw * 4) as usize;
        let dest = (((y + j) * w + x) * 4) as usize;
        let len = (dw * 4) as usize;
        out[dest..dest + len].copy_from_slice(&src[start..start + len]);
    }
    let c = &mut Canvas::new(out, w as i32, h as i32);
    let accent = match l.style {
        1 => LIME,
        2 => BLUE,
        3 => AQUA,
        _ => ICE,
    };
    c.rrect((24., 24.), (404., 523.), 18., PANEL, 0.985, None);
    c.rrect((24., 24.), (404., 523.), 18., WHITE, 0.17, Some(1.));
    c.rrect((46., 47.), (52., 70.), 3., accent, 1., None);
    c.text(&[("Speedometer", WHITE)], 148., 48., 1.27, 0.);
    c.text(&[("F6  SAVE", accent)], 333., 52., 0.97, 0.);
    let top = [84., 140., 198., 258., 318., 376., 432.][l.focus as usize];
    c.rrect((35., top), (393., top + 53.), 9., accent, 0.09, None);
    c.rrect((35., top), (393., top + 53.), 9., accent, 0.85, Some(1.5));

    c.text(&[("Style", MUTED)], 77., 103., 1., 0.);
    c.text(&[("Units", MUTED)], 77., 159., 1., 0.);
    c.rrect((126., 92.), (382., 128.), 7., TRACK, 1., None);
    c.text(&[(STYLES[l.style as usize], WHITE)], 254., 103., 1., 0.);
    for (x, a) in [(146., -1.), (362., 1.)] {
        c.polygon(
            &[(x - 4. * a, 103.), (x + 4. * a, 110.), (x - 4. * a, 117.)],
            accent,
        );
    }
    for (x, label, on) in [(126., "KM/H", !l.mph), (258., "MPH", l.mph)] {
        c.rrect(
            (x, 148.),
            (x + 124., 184.),
            7.,
            if on { accent } else { TRACK },
            1.,
            None,
        );
        c.text(
            &[(label, if on { INK } else { WHITE })],
            x + 62.,
            159.,
            1.,
            0.,
        );
    }
    for (i, (name, v, ratio)) in [
        ("Scale", format!("{}%", l.zoom), (l.zoom - 50) as f32 / 150.),
        (
            "Position X",
            format!("{:.1}%", l.x as f32 / 10.),
            l.x as f32 / 1000.,
        ),
        (
            "Position Y",
            format!("{:.1}%", l.y as f32 / 10.),
            l.y as f32 / 1000.,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 240. + 60. * i as f32;
        c.text(
            &[(name, WHITE)],
            48. + 6. * name.len() as f32,
            y - 30.,
            1.,
            0.,
        );
        c.text(&[(&v, accent)], 380. - 6. * v.len() as f32, y - 30., 1., 0.);
        let x = 52. + 324. * ratio;
        c.rrect((52., y - 3.), (376., y + 3.), 3., TRACK, 1., None);
        if x > 56. {
            c.rrect((52., y - 3.), (x, y + 3.), 3., accent, 1., None);
        }
        c.rrect((x - 8., y - 8.), (x + 8., y + 8.), 8., WHITE, 1., None);
    }

    c.text(&[("Position", MUTED)], 85., 396., 0.88, 0.);
    for (x, name, on) in [(140., "Standard", !l.above), (264., "Above Map", l.above)] {
        c.rrect(
            (x, 384.),
            (x + 118., 420.),
            7.,
            if on { accent } else { TRACK },
            1.,
            None,
        );
        c.text(
            &[(name, if on { INK } else { WHITE })],
            x + 59.,
            396.,
            0.9,
            0.,
        );
    }

    c.text(&[("Tracking control icon", WHITE)], 151., 452., 0.83, 0.);
    for (x, name, on) in [(268., "OFF", !l.tracking), (328., "ON", l.tracking)] {
        c.rrect(
            (x, 441.),
            (x + 54., 476.),
            7.,
            if on { accent } else { TRACK },
            1.,
            None,
        );
        c.text(
            &[(name, if on { INK } else { WHITE })],
            x + 27.,
            452.,
            0.9,
            0.,
        );
    }
    c.text(
        &[
            ("TAB", accent),
            (" Next  ", MUTED),
            ("SHIFT+TAB", accent),
            (" Back  ", MUTED),
            ("L/R", accent),
            (" Adjust", MUTED),
        ],
        214.,
        497.,
        0.76,
        0.,
    );
    if let Some((x, y)) = l.pointer {
        let (x, y) = (x as f32, y as f32);
        c.rrect((x - 5., y - 5.), (x + 5., y + 5.), 5., INK, 1., None);
        c.rrect((x - 4., y - 4.), (x + 4., y + 4.), 4., WHITE, 1., None);
    }
    (w, h)
}
pub(super) fn interact(l: &mut Layout, drag: &mut Option<i32>, down: bool, pressed: bool) {
    if !down {
        *drag = None;
        return;
    }
    let Some((x, y)) = l.pointer else { return };
    if pressed {
        *drag = None;
        if (126..382).contains(&x) {
            if (92..128).contains(&y) {
                l.focus = 0;
                l.adjust(if x < 172 { -1 } else { 1 }, false);
            }
            if (148..184).contains(&y) {
                l.focus = 1;
                l.mph = x >= 254;
            }
        }
        if (268..382).contains(&x) && (441..476).contains(&y) {
            l.focus = 6;
            l.tracking = x >= 325;
        }
        if (140..382).contains(&x) && (384..420).contains(&y) {
            l.focus = 5;
            l.position(x >= 261);
        }
        if (40..389).contains(&x) {
            for i in 0..3 {
                if (y - 240 - 60 * i).abs() <= 15 {
                    l.focus = i + 2;
                    *drag = Some(i);
                }
            }
        }
    }
    let ratio = (x - 52).clamp(0, 324);
    match *drag {
        Some(0) => l.zoom = 50 + (ratio * 150 + 162) / 324,
        Some(1) => l.x = (ratio * 1000 + 162) / 324,
        Some(2) => l.y = (ratio * 1000 + 162) / 324,
        _ => {}
    }
}
#[test]
fn editor_settings() {
    let mut l = Layout::parse("x=120\ny=870\nscale=125\n");
    assert_eq!(
        (l.x, l.y, l.zoom, l.style == 1, l.mph),
        (120, 870, 125, false, false)
    );
    assert_eq!(l.speed(27.77778), 100);
    let mut drag = None;
    for xy in [(235, 105), (321, 160), (52, 240)] {
        l.pointer = Some(xy);
        interact(&mut l, &mut drag, true, true);
    }
    assert!(l.style == 1 && l.mph);
    assert_eq!(l.speed(27.77778), 62);
    assert_eq!(l.zoom, 50);
    l.pointer = Some((490, 240));
    interact(&mut l, &mut drag, true, false);
    assert_eq!(l.zoom, 200);
    for (y, x) in [(300, 214), (360, 376)] {
        l.pointer = Some((x, y));
        interact(&mut l, &mut drag, true, true);
    }
    assert_eq!((l.x, l.y), (500, 1000));
    l.pointer = None;
    l.focus = 0;
    assert_eq!(Layout::parse(&l.encode()), l);
}
#[test]
fn editor_preview() {
    let mut l = Layout {
        style: 0,
        edit: true,
        focus: 5,
        ..DEFAULT
    };
    l.pointer = Some((310, 402));
    interact(&mut l, &mut None, true, true);
    assert!(l.above);
    l.pointer = None;
    let (dw, dh, _, _) = l.rect(1600, 900);
    let mut small = vec![0; (dw * dh * 4) as usize];
    render(&mut small, (dw, dh), 126, "4", 6480., 0.72, 0.89, "KM/H");
    let mut out = vec![];
    let (w, h) = compose(&mut out, &small, l, 1600, 900);
    assert_eq!(out.len(), (w * h * 4) as usize);
    let mut pixels = vec![];
    for y in 0..660 {
        pixels.extend_from_slice(&out[(y * 1600) * 4..(y * 1600 + 425) * 4]);
    }
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    std::fs::write("target/editor.bgra", pixels).unwrap();
}

#[test]
fn keyboard_cycle() {
    let mut l = DEFAULT;
    l.adjust(1, false);
    assert!(l.style == 1);
    l.select(false);
    l.adjust(1, false);
    assert!(l.mph);
    l.select(false);
    l.adjust(1, false);
    assert_eq!(l.zoom, 105);
    l.select(false);
    l.adjust(-1, false);
    assert_eq!((l.x, l.y), (981, 968));
    l.adjust(1, true);
    assert_eq!(l.x, 982);
    l.select(false);
    l.adjust(1, false);
    assert_eq!((l.x, l.y), (982, 973));
    l.select(false);
    assert_eq!(l.focus, 5);
    l.adjust(1, false);
    assert!(l.above);
    l.adjust(-1, false);
    assert_eq!((l.x, l.y, l.zoom), (982, 973, 105));
    l.select(false);
    assert_eq!(l.focus, 6);
    l.adjust(-1, false);
    assert!(!l.tracking);
    assert!(!Layout::parse(&l.encode()).tracking);
    l.select(false);
    assert_eq!(l.focus, 0);
    l.select(true);
    assert_eq!(l.focus, 6);
}
