//! The units of the base. A request is sorted as a recruit is on Mother Base: first the
//! unit it belongs to, and from the unit follow what is done with it ([`Course`]) and the
//! kinds it can be. One choice, so the answers cannot contradict each other: a comparison
//! of tools goes to R&D and is never taken for an audit of the project.

use crate::Kind;
use magi_router::Course;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unit {
    /// Investigates what is outside and makes what is not there yet.
    Rnd,
    /// Keeps up what is there: structure, speed, documents, installation, data. Everything
    /// about magi itself is its own, whatever is done with it ([`Kind::Mag`]).
    Base,
    /// Heals: faults and known holes.
    Medical,
    /// Goes into the field: tries what exists.
    Combat,
    /// Looks for a way in: security tests.
    Intel,
    /// Goes over what exists and judges it.
    Audit,
    /// Everything that is not software: writing, travel, home, money.
    Support,
}

use Unit::*;

impl Unit {
    pub const ALL: [Unit; 7] = [Rnd, Base, Medical, Combat, Intel, Audit, Support];

    /// The name in Metatron's JSON.
    pub fn key(self) -> &'static str {
        match self {
            Rnd => "rnd",
            Base => "base",
            Medical => "medical",
            Combat => "combat",
            Intel => "intel",
            Audit => "audit",
            Support => "support",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Rnd => "R&D",
            Base => "Base Development",
            Medical => "Medical",
            Combat => "Combat",
            Intel => "Intel",
            Audit => "Audit",
            Support => "Support",
        }
    }

    pub fn from_key(key: &str) -> Option<Unit> {
        Unit::ALL.into_iter().find(|u| key.trim().eq_ignore_ascii_case(u.key()))
    }

    /// What the unit does, as Metatron reads it.
    pub fn about(self) -> &'static str {
        match self {
            Rnd => {
                "research and development. Studies or compares things outside the project (tools, libraries, \
                 products, ideas), designs, or makes something new: an app, a prototype, a feature"
            }
            Base => {
                "looks after the project that is there: refactoring, renaming, speed, documentation, \
                 configuration, versions, servers, data, automation"
            }
            Medical => "repairs: a bug, an error, something broken, holes already found",
            Combat => "tries the project's own software in the field and tells whether it works; nothing is repaired",
            Intel => {
                "security test of the project's own software: is there a way in, a hole, a leak, a vulnerability; \
                 nothing is changed"
            }
            Audit => {
                "goes over something that is already there (the project's code, a text, a contract) and judges it; \
                 nothing is changed. Never for comparing tools or products"
            }
            Support => {
                "everyday life, not software: letters, plans, travel, shopping, money, home, health, food, events"
            }
        }
    }

    /// What its work is for.
    pub fn course(self) -> Course {
        match self {
            Rnd | Base | Medical | Support => Course::Create,
            Combat => Course::Test,
            Intel | Audit => Course::Audit,
        }
    }

    pub fn kinds(self) -> impl Iterator<Item = Kind> {
        Kind::ALL.into_iter().filter(move |k| k.unit() == self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_unit_has_a_name_and_kinds_of_its_own() {
        for u in Unit::ALL {
            assert_eq!(Unit::from_key(&u.key().to_uppercase()), Some(u));
            assert!(u.kinds().next().is_some() && !u.about().is_empty(), "{u:?}");
        }
        assert_eq!(Unit::ALL.map(|u| u.kinds().count()).iter().sum::<usize>(), Kind::ALL.len());
        assert_eq!(Unit::from_key("r&d"), None);
    }

    #[test]
    fn who_examines_or_tries_never_makes() {
        assert_eq!(Kind::Int.unit().course(), Course::Audit);
        assert_eq!(Kind::Aud.unit().course(), Course::Audit);
        assert_eq!(Kind::Tst.unit().course(), Course::Test);
        assert_eq!(Kind::Res.unit().course(), Course::Create, "research is written down");
    }
}
