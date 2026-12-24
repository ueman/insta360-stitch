//! Synthetic X4 metadata. No footage, serial number or GPS data required.
mod common;
use common::*;
use insta360_stitch::{math::IDENTITY, parse_trailer, LensModel, OffsetState, Trailer};

const V1: &str = "2_2900_4000_3000_0_0_90_2900_12000_3000_0_0_90_16000_6000_1095";
const V3: &str = concat!(
    "2_1.948_4600_4610_4010_2998_0.5_0.1_89_0_0_0_0.38_1.35_-4.1_0.001_-0.002_16000_6000_71_",
    "1.948_4620_4590_11990_3001_-0.2_0.3_91_0_0_-0.031_0.39_1.34_-4_0_0_16000_6000_71_197632"
);

fn fields(crop: u64) -> Vec<Vec<u8>> {
    let window: Vec<u8> = [8000, 6000, crop, crop]
        .into_iter()
        .enumerate()
        .flat_map(|(i, v)| field_varint(i as u64 + 1, v))
        .collect();
    vec![
        field_bytes(54, V3.as_bytes()),
        field_bytes(5, V1.as_bytes()),
        field_bytes(2, b"Insta360 X4"),
        field_bytes(27, &window),
        field_varint(80, 1),
        field_varint(24, 1_000_000),
    ]
}

fn parse(fields: &[Vec<u8>]) -> Trailer {
    parse_trailer(&trailer(&[metadata(fields)])).unwrap()
}

#[test]
fn x4_uses_the_v3_pose_and_centres_both_sensor_windows() {
    for (width, size) in [(5632, 3840), (5760, 2880), (5760, 1920)] {
        let t = parse(&fields(width));
        assert!(t.is_x4());
        assert!(t.offset_v6.is_none());
        assert_eq!(t.lens_angles(0), [0.5, 0.1, 89.0]);
        assert_eq!(t.lens_angles(1), [-0.2, 0.3, 91.0]);
        let model = LensModel::new(&t, size, IDENTITY).unwrap();
        let k = (size - 1) as f64 / (width - 1) as f64;
        let half = width as f64 / 2.0;
        let [a, b] = model.lenses;
        assert!((a.cx - (half + 10.0) * k).abs() < 1e-8);
        assert!((b.cx - (half - 10.0) * k).abs() < 1e-8);
        assert!((a.cy - (half - 2.0) * k).abs() < 1e-8);
        assert!((b.cy - (half + 1.0) * k).abs() < 1e-8);
        let mei = a.mei.unwrap();
        assert!((mei.fx - 4600.0 * k).abs() < 1e-8);
        assert_eq!(
            mei.distortion,
            [0.38, 1.35, -4.1, 0., 0., -0.002, 0.001, 0., 0., 0., 0., 0., 0.]
        );
        assert!(model.blend.is_some());
    }
}

#[test]
fn x4_does_not_guess_bad_calibration_or_another_camera() {
    for (index, replacement) in [
        (0, field_bytes(54, b"")),
        (
            0,
            field_bytes(54, V3.replace("197632", "394240").as_bytes()),
        ),
        (0, field_bytes(54, V3.replace("4600", "NaN").as_bytes())),
        (
            0,
            field_bytes(54, V3.replace("6000_71", "6000_113").as_bytes()),
        ),
        (0, field_bytes(54, V3.replace("1.948", "0.5").as_bytes())),
        (1, field_bytes(5, OFFSET.as_bytes())),
        (2, field_bytes(2, b"Insta360 X4 Air")),
        (3, field_bytes(27, b"")),
        (4, field_varint(80, 0)),
    ] {
        let mut f = fields(5632);
        f[index] = replacement;
        assert!(LensModel::new(&parse(&f), 3840, IDENTITY).is_err());
    }
}

#[test]
fn x4_auto_guard_and_manual_corrections_use_the_recorded_lenses() {
    let mut f = fields(5632);
    f.push(field_varint(68, 6));
    let focal =
        |t: &Trailer| LensModel::new(t, 5632, IDENTITY).map(|m| m.lenses[0].mei.unwrap().fx);
    assert!(focal(&parse(&f)).is_err());
    f.push(field_varint(104, 3));
    let mut t = parse(&f);
    assert_eq!(focal(&t).unwrap(), 4600.0);
    t.offset_state = OffsetState::ProtectA;
    assert_eq!(focal(&t).unwrap(), 4600.0 * 1.014);
    t.offset_state = OffsetState::ProtectS;
    assert_eq!(focal(&t).unwrap(), 4600.0 * 1.016);
    t.offset_state = OffsetState::DivingWater;
    assert!(focal(&t).is_err());
}

fn cut(second_ms: f64) -> Vec<u8> {
    let mut map = vec![0; 56];
    for (i, n) in [32u32, 1, 32, 2].into_iter().enumerate() {
        map[i * 4..i * 4 + 4].copy_from_slice(&n.to_le_bytes());
    }
    for ms in [0.0f64, 20.0, 10.0, second_ms] {
        map.extend(ms.to_le_bytes());
    }
    let mut times = vec![];
    for ts in [1_000_000u64, 1_010_000, 1_020_015, 1_030_010] {
        times.extend(ts.to_le_bytes());
        times.extend(0.002f64.to_le_bytes());
    }
    trailer(&[
        metadata(&fields(5760)),
        record(0x400, &times),
        record(0x8000, &map),
    ])
}

#[test]
fn x4_simple_cut_selects_the_corresponding_exposure() {
    let t = parse_trailer(&cut(30.0)).unwrap();
    assert_eq!(t.first_frame_us, Some(1_020_015.0));
    assert_eq!(
        insta360_stitch::frame_times_us(&t, 2, 100.0),
        [1_019_015.0, 1_029_010.0]
    );
    assert!(parse_trailer(&cut(35.0)).is_err());
    assert!(parse_trailer(&cut(f64::NAN)).is_err());
}
