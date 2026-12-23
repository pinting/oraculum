//! The corpus format: a list of groups.
//!
//! A group names one idea, carries the `expect` that idea asserts and the texts
//! it asserts it over, so the expectation is written once per idea rather than
//! once per text, and a failure can say which idea broke.
//!
//! ```yaml
//! - group: a column has to exist
//!   expect: stuck
//!   queries:
//!     - SELECT nothing FROM users;
//! ```

use std::fmt;

use serde::Deserialize;

/// The two ways feeding a text can go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Expectation {
    /// Every character is permitted, and the text is whole after the last.
    Completed,
    /// Some character is refused, or the text ends unfinished.
    Stuck,
}

impl fmt::Display for Expectation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Completed => "completed",
            Self::Stuck => "stuck",
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    group: String,
    expect: Expectation,
    #[serde(alias = "queries", alias = "scripts")]
    texts: Vec<String>,
}

/// One text, with the group it was declared in for the report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub group: String,
    pub text: String,
    pub expect: Expectation,
}

/// The corpus in `yaml`, flattened, every text tagged with its group.
pub fn read(yaml: &str) -> Result<Vec<Record>, serde_yaml::Error> {
    let groups: Vec<Group> = serde_yaml::from_str(yaml)?;

    Ok(groups
        .into_iter()
        .flat_map(
            |Group {
                 group,
                 expect,
                 texts,
             }| {
                texts.into_iter().map(move |text| Record {
                    group: group.clone(),
                    text,
                    expect,
                })
            },
        )
        .collect())
}
