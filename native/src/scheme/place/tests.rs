use super::*;

fn all() -> Vec<Floor> {
    use StepName::*;
    floors(&[Code, Check, Accept, Merge, Review, Run, Base, Release, Live], true, &[])
}

#[test]
fn whole_scheme_fits_any_window() {
    for size in [(500., 280.), (812., 482.), (2200., 1100.)] {
        let camera = Camera::new(&all(), size, Look::default());
        for f in all() {
            let p = camera.project((f.x + f.w, DEEP / 2., f.z));
            assert!(p.0 <= size.0 && p.1 <= size.1 && p.0 >= 0. && p.1 >= 0., "{size:?} {p:?}");
        }
    }
}

#[test]
fn zoom_keeps_the_place_under_the_pointer() {
    let (size, spot) = ((812., 482.), (120., 20., 100.));
    let before = Camera::new(&all(), size, Look::default()).project(spot);
    let after = Camera::new(&all(), size, Look::default().zoomed(1.8, before)).project(spot);
    assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01);
}

#[test]
fn turning_stops_at_the_edges() {
    let look = Look::default().turned(900., -900.);
    assert_eq!((look.yaw, look.pitch), (YAWS.1, PITCHES.0));
}
