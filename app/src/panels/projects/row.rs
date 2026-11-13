//! How a repository row fits its width (spec R3.3): the branch shortens
//! first, then the `↑` and counts go, and the name shortens last.

use gpui_kit::{Pixels, px};

/// The narrowest a shortened branch gets: about two characters and `…`.
pub const BRANCH_MIN: Pixels = px(28.);

/// The widths of a repository row's parts, laid out in full. `counts` and
/// `branch` include the gap before them; `fixed` is what never shortens
/// or goes: operation, `slow`, the dot and their gaps.
#[derive(Clone, Copy, Debug)]
pub struct Widths {
    pub name: Pixels,
    pub branch: Pixels,
    pub counts: Pixels,
    pub fixed: Pixels,
}

/// What a row shows in `available`: the branch's width, and whether the
/// counts show. The name takes what is left, shortening when that is less
/// than its width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub branch: Pixels,
    pub counts: bool,
}

pub fn fit(available: Pixels, widths: Widths) -> Fit {
    let Widths { name, branch, counts, fixed } = widths;
    let shortest = branch.min(BRANCH_MIN);
    let room = available - name - counts - fixed;
    if room >= branch {
        Fit { branch, counts: true }
    } else if room >= shortest {
        Fit { branch: room, counts: true }
    } else {
        Fit { branch: shortest, counts: false }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::{BRANCH_MIN, Fit, Widths, fit};

    const ROW: Widths = Widths { name: px(100.), branch: px(60.), counts: px(50.), fixed: px(20.) };

    #[test]
    fn a_wide_row_shows_everything_in_full() {
        assert_eq!(fit(px(500.), ROW), Fit { branch: px(60.), counts: true });
        assert_eq!(fit(px(230.), ROW), Fit { branch: px(60.), counts: true });
    }

    #[test]
    fn the_branch_shortens_first_then_the_counts_go() {
        assert_eq!(fit(px(200.), ROW), Fit { branch: px(30.), counts: true });
        assert_eq!(fit(px(198.), ROW), Fit { branch: BRANCH_MIN, counts: true });
        assert_eq!(fit(px(197.), ROW), Fit { branch: BRANCH_MIN, counts: false });
        // With the counts gone the name has room; narrower still, it shortens.
        assert_eq!(fit(px(60.), ROW), Fit { branch: BRANCH_MIN, counts: false });
    }

    #[test]
    fn a_short_branch_never_grows_to_the_minimum() {
        let row = Widths { branch: px(12.), ..ROW };
        assert_eq!(fit(px(150.), row), Fit { branch: px(12.), counts: false });
    }

    #[test]
    fn narrowing_never_widens_anything() {
        let mut last = fit(px(400.), ROW);
        for available in (0..400).rev() {
            let now = fit(px(available as f32), ROW);
            assert!(
                now.branch <= last.branch && (last.counts || !now.counts),
                "at {available}: {now:?} after {last:?}"
            );
            last = now;
        }
    }
}
