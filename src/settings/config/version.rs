// SPDX-License-Identifier: MIT
//! This module parses PEP 440 version strings and evaluates `required-version` specifiers.

use std::sync::LazyLock;

use regex::Regex;

use crate::outcome::error::{Error, Result};

static VERSION_RE: LazyLock<Regex> =
    LazyLock::new(|| crate::compile_regex(r"\A(\d+(?:\.\d+)*)(?:(a|b|rc)(\d+))?(?:\.dev(\d+))?\z"));

static SPEC_RE: LazyLock<Regex> = LazyLock::new(|| crate::compile_regex(r"\A\s*(==|!=|>=|<=|>|<)\s*(\S+?)\s*\z"));

/// This enum orders a `.dev` suffix on a pre-release before the pre-release itself.
/// Variant order defines the derived sort order: `.dev` precedes a pre-release with no `.dev` suffix.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum DevSuffix {
    Dev(u64),
    Absent,
}

/// This enum orders the PEP 440 stages of a release segment.
/// Variant order defines the derived sort order: bare `.dev`, alpha, beta, release candidate, then the final release.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ReleaseStage {
    Dev(u64),
    Alpha(u64, DevSuffix),
    Beta(u64, DevSuffix),
    ReleaseCandidate(u64, DevSuffix),
    Final,
}

/// This struct stores the comparable parts of a PEP 440 version.
/// Field order defines the derived sort key: release segments, then release stage.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct VersionKey {
    release: Vec<u64>,
    stage: ReleaseStage,
}

fn version_key(text: &str) -> Result<VersionKey> {
    let invalid = || Error::config(format!("\"{text}\" is not a version, such as 0.0.4"));
    let captures = VERSION_RE.captures(text).ok_or_else(invalid)?;
    let mut release =
        captures[1].split('.').map(|part| part.parse().map_err(|_| invalid())).collect::<Result<Vec<u64>>>()?;
    // PEP 440 pads the shorter release with zeros, so `0.0.4` equals `0.0.4.0` and sorts before `0.0.4.0.1`.
    while release.last() == Some(&0) {
        release.pop();
    }
    let dev = match captures.get(4) {
        Some(matched) => DevSuffix::Dev(matched.as_str().parse().map_err(|_| invalid())?),
        None => DevSuffix::Absent,
    };
    let stage = match captures.get(2).map(|matched| matched.as_str()) {
        Some("a") => ReleaseStage::Alpha(captures[3].parse().map_err(|_| invalid())?, dev),
        Some("b") => ReleaseStage::Beta(captures[3].parse().map_err(|_| invalid())?, dev),
        Some("rc") => ReleaseStage::ReleaseCandidate(captures[3].parse().map_err(|_| invalid())?, dev),
        _ => match dev {
            DevSuffix::Dev(number) => ReleaseStage::Dev(number),
            DevSuffix::Absent => ReleaseStage::Final,
        },
    };
    Ok(VersionKey { release, stage })
}

/// `Comparison` is the comparison of a specifier such as `>=0.0.4`.
#[derive(Clone, Copy)]
enum Comparison {
    Equal,
    NotEqual,
    AtLeast,
    AtMost,
    Above,
    Below,
}

impl Comparison {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "==" => Self::Equal,
            "!=" => Self::NotEqual,
            ">=" => Self::AtLeast,
            "<=" => Self::AtMost,
            ">" => Self::Above,
            "<" => Self::Below,
            _ => return None,
        })
    }

    fn accepts(self, have: &VersionKey, target: &VersionKey) -> bool {
        match self {
            Self::Equal => have == target,
            Self::NotEqual => have != target,
            Self::AtLeast => have >= target,
            Self::AtMost => have <= target,
            Self::Above => have > target,
            Self::Below => have < target,
        }
    }
}

/// Reports whether `version` satisfies every comma-separated clause of `specifier`.
pub(super) fn meets(version: &str, specifier: &str) -> Result<bool> {
    let have = version_key(version)?;
    for clause in specifier.split(',') {
        let not_a_comparison = || Error::config(format!("\"{}\" is not a comparison, such as >=0.0.4", clause.trim()));
        let captures = SPEC_RE.captures(clause).ok_or_else(not_a_comparison)?;
        let comparison = Comparison::parse(&captures[1]).ok_or_else(not_a_comparison)?;
        if !comparison.accepts(&have, &version_key(&captures[2])?) {
            return Ok(false);
        }
    }
    Ok(true)
}
