//! How long the models reason. METATRON reads how hard a request is, which is not how large:
//! a rename in fifty files is large and easy, a race in one line is small and hard. The
//! code turns that into the effort of each archangel.

use crate::Angel;

/// How hard a request is to get right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Difficulty {
    Easy,
    #[default]
    Medium,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Medium, Difficulty::Hard];

    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Easy => "easy",
            Difficulty::Medium => "medium",
            Difficulty::Hard => "hard",
        }
    }

    /// The effort an archangel deserves.
    ///
    /// - Reading a project needs little, whatever is done with it.
    /// - Whoever reviews never goes below medium, and so whoever fixes, who is called only
    ///   when something is wrong: they are the net under a request that was read as easy.
    /// - Nothing above high: `xhigh` and `max` are for the user to ask.
    pub fn effort(self, angel: Angel) -> &'static str {
        use Difficulty::*;
        match (angel, self) {
            (Angel::Uriel, Easy | Medium) => "low",
            (Angel::Uriel, Hard) => "medium",
            (Angel::Gabriel | Angel::Michael | Angel::Remiel, Easy) => "low",
            (Angel::Raphael | Angel::Raguel, Easy) => "medium",
            (_, Medium) => "medium",
            (_, Hard) => "high",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harder_never_means_less_effort_and_the_net_stays_up() {
        let level = |e: &str| ["low", "medium", "high"].iter().position(|x| *x == e).unwrap();
        for angel in Angel::ALL {
            let [easy, medium, hard] = Difficulty::ALL.map(|d| level(d.effort(angel)));
            assert!(easy <= medium && medium < hard, "{angel:?}");
        }
        assert_eq!(Difficulty::Easy.effort(Angel::Raguel), "medium");
        assert_eq!(Difficulty::Easy.effort(Angel::Raphael), "medium");
    }
}
