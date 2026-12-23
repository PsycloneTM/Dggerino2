// SPDX-License-Identifier: MIT
//! The saved filters of `/filtering/filters` and the set a split applies: `FilterRecord` and
//! `FilterSet`.

use serde::Deserialize;

use super::{Filter, Subject, Type};

/// One entry of `/filtering/filters`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SavedFilter {
    /// What the user called it.
    pub name: String,
    /// The expression.
    pub filter: String,
    /// A UUID, which splits refer to.
    pub id: String,
}

/// A saved filter, parsed.
#[derive(Debug, Clone)]
pub struct FilterRecord {
    /// What the user called it.
    pub name: String,
    /// The expression.
    pub text: String,
    /// A UUID, which splits refer to.
    pub id: String,
    /// `None` if it doesn't parse or isn't a yes-or-no question.
    filter: Option<Filter>,
}

impl From<SavedFilter> for FilterRecord {
    fn from(saved: SavedFilter) -> Self {
        let filter = Filter::parse(&saved.filter)
            .ok()
            .filter(|filter| filter.return_type() == Type::Bool);
        Self {
            name: saved.name,
            text: saved.filter,
            id: saved.id,
            filter,
        }
    }
}

impl FilterRecord {
    /// Whether it parsed and asks a yes-or-no question.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.filter.is_some()
    }

    /// Whether the message passes; false for an invalid filter.
    #[must_use]
    pub fn filter(&self, subject: &Subject<'_>) -> bool {
        self.filter
            .as_ref()
            .is_some_and(|filter| filter.matches(subject))
    }
}

/// The filters of one split.
#[derive(Debug, Clone, Default)]
pub struct FilterSet {
    filters: Vec<FilterRecord>,
}

impl FilterSet {
    /// Those of `records` whose id is in `ids`.
    #[must_use]
    pub fn new(records: &[FilterRecord], ids: &[String]) -> Self {
        Self {
            filters: records
                .iter()
                .filter(|record| ids.contains(&record.id))
                .cloned()
                .collect(),
        }
    }

    /// Whether the message passes every filter.
    #[must_use]
    pub fn filter(&self, subject: &Subject<'_>) -> bool {
        self.filters.iter().all(|record| record.filter(subject))
    }
}
