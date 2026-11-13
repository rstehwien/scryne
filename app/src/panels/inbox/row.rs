//! What an Inbox row shows that is worked out, not drawn (spec 010 R3):
//! its time in state, and how its parts fit a narrow row.

use std::time::Duration;

use gpui_kit::{Pixels, px};

/// Time in state (R3.1): `now` under a minute, then whole minutes, hours
/// and days.
pub fn elapsed(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    match (minutes, minutes / 60, minutes / (24 * 60)) {
        (0, ..) => "now".into(),
        (m, 0, _) => format!("{m}m"),
        (_, h, 0) => format!("{h}h"),
        (.., d) => format!("{d}d"),
    }
}

/// The widths of a row's parts, laid out in full. `fixed` is what never
/// shortens: the time and the gaps.
#[derive(Clone, Copy, Debug)]
pub struct Widths {
    pub label: Pixels,
    pub detail: Pixels,
    pub fixed: Pixels,
}

/// The widths a row gives its label and its detail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub label: Pixels,
    pub detail: Pixels,
}

/// The narrowest a shortened detail gets before it goes: about two
/// characters and `…`.
pub const DETAIL_MIN: Pixels = px(24.);

/// What a row shows in `available` (R3.2): the detail shortens first, then
/// goes, then the label shortens. The time never does.
pub fn fit(available: Pixels, widths: Widths) -> Fit {
    let Widths { label, detail, fixed } = widths;
    let room = available - fixed - label;
    if room >= detail {
        Fit { label, detail }
    } else if room >= detail.min(DETAIL_MIN) {
        Fit { label, detail: room }
    } else {
        Fit { label: label.min(available - fixed).max(px(0.)), detail: px(0.) }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::px;

    use super::{DETAIL_MIN, Fit, Widths, elapsed, fit};

    #[test]
    fn time_in_state_is_now_then_minutes_hours_and_days() {
        let secs = Duration::from_secs;
        for (time, want) in [
            (secs(0), "now"),
            (secs(59), "now"),
            (secs(60), "1m"),
            (secs(4 * 60 + 59), "4m"),
            (secs(59 * 60 + 59), "59m"),
            (secs(60 * 60), "1h"),
            (secs(2 * 3600 + 3599), "2h"),
            (secs(23 * 3600 + 3599), "23h"),
            (secs(24 * 3600), "1d"),
            (secs(3 * 86400 + 86399), "3d"),
            (secs(400 * 86400), "400d"),
        ] {
            assert_eq!(elapsed(time), want, "{time:?}");
        }
    }

    const ROW: Widths = Widths { label: px(100.), detail: px(80.), fixed: px(30.) };

    #[test]
    fn a_wide_row_shows_everything_in_full() {
        assert_eq!(fit(px(500.), ROW), Fit { label: px(100.), detail: px(80.) });
        assert_eq!(fit(px(210.), ROW), Fit { label: px(100.), detail: px(80.) });
    }

    #[test]
    fn the_detail_shortens_first_then_goes_then_the_label_shortens() {
        assert_eq!(fit(px(180.), ROW), Fit { label: px(100.), detail: px(50.) });
        assert_eq!(fit(px(154.), ROW), Fit { label: px(100.), detail: DETAIL_MIN });
        // Too little room for the shortest detail: it goes, and the label
        // keeps its width while it fits.
        assert_eq!(fit(px(153.), ROW), Fit { label: px(100.), detail: px(0.) });
        assert_eq!(fit(px(130.), ROW), Fit { label: px(100.), detail: px(0.) });
        assert_eq!(fit(px(90.), ROW), Fit { label: px(60.), detail: px(0.) });
        assert_eq!(fit(px(20.), ROW), Fit { label: px(0.), detail: px(0.) });
    }

    #[test]
    fn a_short_detail_never_grows_to_the_minimum() {
        let row = Widths { detail: px(12.), ..ROW };
        assert_eq!(fit(px(142.), row), Fit { label: px(100.), detail: px(12.) });
        assert_eq!(fit(px(141.), row), Fit { label: px(100.), detail: px(0.) });
    }

    #[test]
    fn narrowing_never_widens_anything() {
        let mut last = fit(px(400.), ROW);
        for available in (0..400).rev() {
            let now = fit(px(available as f32), ROW);
            assert!(now.label <= last.label && now.detail <= last.detail, "at {available}: {now:?} after {last:?}");
            assert!(
                now.label == ROW.label || now.detail == px(0.),
                "at {available}: the label shortened before the detail went"
            );
            last = now;
        }
    }
}
