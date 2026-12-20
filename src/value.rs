use crate::{Result, diagnostic::error};
use serde::{Deserialize, Serialize};
use std::fmt;
use time::{Duration as Span, OffsetDateTime, format_description::well_known::Rfc3339};

pub(crate) const MAX_TEXT: usize = 16_384;
/// An exact, minute-aligned instant. Comparisons use UTC. Display keeps the offset.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Moment(OffsetDateTime);

impl Moment {
    pub fn parse(raw: &str) -> Result<Self> {
        let invalid = || {
            error(
                "E012",
                "time",
                format!("Invalid instant {raw:?}"),
                "Use a whole minute and an explicit RFC 3339 offset, e.g. 2026-12-18T16:00:00-05:00",
            )
        };
        let date = OffsetDateTime::parse(raw, &Rfc3339).map_err(|_| invalid())?;
        // Fractional precision past the ninth digit can be truncated. Reject
        // even a sub-nanosecond remainder instead of rounding it to a minute.
        let remainder = raw.split_once('.').is_some_and(|(_, suffix)| {
            suffix
                .bytes()
                .take_while(u8::is_ascii_digit)
                .any(|b| b != b'0')
        });
        if date.second() != 0 || date.nanosecond() != 0 || remainder {
            return Err(invalid());
        }
        Ok(Self(date))
    }
    pub fn plus(self, minutes: i64) -> Option<Self> {
        let d = self
            .0
            .checked_add(Span::seconds(minutes.checked_mul(60)?))?;
        ((0..=9999).contains(&d.year())).then_some(Self(d))
    }
    pub(crate) fn since(self, earlier: Self) -> i64 {
        (self.0 - earlier.0).whole_minutes()
    }
}
impl fmt::Display for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.format(&Rfc3339).map_err(|_| fmt::Error)?)
    }
}
impl Serialize for Moment {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Moment {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Self::parse(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Type {
    Int,
    Bool,
    Text,
    Instant,
    Duration,
    Calendar,
    Id(String),
    Evidence(Box<Type>),
    Draft,
}
impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(t) => write!(f, "{t}Id"),
            Self::Evidence(t) => write!(f, "Evidence<{t}>"),
            ty => write!(f, "{ty:?}"),
        }
    }
}

/// Serializable domain values. Evidence can only be confirmed by the host's observation API.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum Value {
    Int(i64),
    Bool(bool),
    Text(String),
    Instant(Moment),
    /// Minutes, with checked arithmetic.
    Duration(i64),
    /// Ordered, non-overlapping availability windows, each half open.
    Calendar(Vec<(Moment, Moment)>),
    Id(String),
    Unknown,
    Disputed,
    Confirmed(Box<Value>),
}
impl Value {
    pub fn instant(raw: &str) -> Result<Self> {
        Ok(Self::Instant(Moment::parse(raw)?))
    }
    pub(crate) fn valid(&self) -> bool {
        match self {
            Self::Text(t) => t.len() <= MAX_TEXT,
            Self::Calendar(slots) => {
                slots.len() <= 128
                    && slots.iter().all(|(a, b)| a < b)
                    && slots.windows(2).all(|w| w[0].1 <= w[1].0)
            }
            Self::Confirmed(_) | Self::Unknown | Self::Disputed => false,
            _ => true,
        }
    }
    pub(crate) fn scalar_type(&self) -> Option<Type> {
        Some(match self {
            Self::Int(_) => Type::Int,
            Self::Bool(_) => Type::Bool,
            Self::Text(_) => Type::Text,
            Self::Instant(_) => Type::Instant,
            Self::Duration(_) => Type::Duration,
            Self::Calendar(_) => Type::Calendar,
            _ => return None,
        })
    }
}
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(t) | Self::Id(t) => f.write_str(t),
            Self::Int(v) => v.fmt(f),
            Self::Bool(v) => v.fmt(f),
            Self::Instant(v) => v.fmt(f),
            Self::Duration(v) => write!(f, "{v}m"),
            Self::Calendar(slots) => write!(f, "{} windows", slots.len()),
            Self::Unknown => f.write_str("unknown"),
            Self::Disputed => f.write_str("disputed"),
            Self::Confirmed(v) => write!(f, "confirmed({v})"),
        }
    }
}

pub(crate) fn work_finish(
    start: Moment,
    mut minutes: i64,
    calendar: &[(Moment, Moment)],
) -> Option<Moment> {
    if minutes < 0 {
        return None;
    }
    if minutes == 0 {
        return Some(start);
    }
    for &(a, b) in calendar {
        let from = start.max(a);
        if from >= b {
            continue;
        }
        let available = b.since(from);
        if minutes <= available {
            return from.plus(minutes);
        }
        minutes -= available;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offsets_compare_by_instant_and_preserve_original_display() {
        let stamp = "2026-12-18T16:00:00-05:00";
        let t = Moment::parse(stamp).unwrap();
        assert_eq!(t.to_string(), stamp);
        assert_eq!(t, Moment::parse("2026-12-18T21:00:00Z").unwrap());
        assert_eq!(t.plus(1).unwrap().to_string(), "2026-12-18T16:01:00-05:00");
        for stamp in ["0000-01-01T00:00:00+08:00", "9999-12-31T23:59:00-05:00"] {
            let instant = Moment::parse(stamp).unwrap();
            assert_eq!(instant.to_string(), stamp);
            assert!(
                instant
                    .plus(if stamp.starts_with('0') { -1 } else { 1 })
                    .is_none()
            );
            assert!(instant.plus(i64::MAX).is_none());
        }
    }
    #[test]
    fn carries_over_breaks_and_compares_offsets() {
        let t = |s: &str| Moment::parse(s).unwrap();
        let slots = [
            (
                t("2026-12-18T09:00:00-05:00"),
                t("2026-12-18T17:00:00-05:00"),
            ),
            (
                t("2026-12-21T09:00:00-05:00"),
                t("2026-12-21T17:00:00-05:00"),
            ),
        ];
        assert_eq!(
            work_finish(t("2026-12-18T21:00:00Z"), 120, &slots),
            Some(t("2026-12-21T10:00:00-05:00"))
        );
        assert_eq!(work_finish(slots[0].0, 961, &slots), None);
        assert!(Moment::parse("2026-12-18T16:00:00").is_err());
    }
}
