//! One section of a table, and the types that a decision reads and gives.

use std::sync::OnceLock;

/// What a decision answers, with the names that its table uses.
pub(crate) trait Answer: Copy + Send + Sync + 'static {
    const NAMES: &'static [(&'static str, Self)];

    fn name(self) -> &'static str;
}

/// A section, read at its first use.
pub(crate) struct Table<A: Answer> {
    pub(super) file: &'static str,
    pub(super) text: &'static str,
    /// Empty if the file has one section.
    pub(super) section: &'static str,
    pub(super) columns: &'static [&'static str],
    rows: OnceLock<Result<Vec<A>, String>>,
}

impl<A: Answer> Table<A> {
    pub(crate) const fn new(
        (file, text): (&'static str, &'static str),
        section: &'static str,
        columns: &'static [&'static str],
    ) -> Self {
        Self {
            file,
            text,
            section,
            columns,
            rows: OnceLock::new(),
        }
    }

    /// The answer for these cells, in the order of the columns.
    pub(crate) fn answer(&self, cells: &[bool]) -> Result<A, String> {
        let rows = self
            .rows
            .get_or_init(|| self.read())
            .as_ref()
            .map_err(Clone::clone)?;
        let place = cells
            .iter()
            .fold(0, |row, &cell| row << 1 | usize::from(cell));
        rows.get(place)
            .copied()
            .ok_or_else(|| self.lacks(&self.beginning(cells)))
    }

    /// The answers of all combinations, from no cell set to all cells set.
    fn read(&self) -> Result<Vec<A>, String> {
        let header = self.section_name() + &self.columns.join("\t") + "\t";
        if !self.text.lines().any(|line| line.starts_with(&header)) {
            return Err(self.lacks(&header));
        }
        (0..1 << self.columns.len())
            .map(|row| self.read_row(&self.cells(row)))
            .collect()
    }

    /// `rattle/decision_table` proves that the first line which begins with a
    /// section's name and these cells ends with the decision's own answer.
    fn read_row(&self, cells: &[bool]) -> Result<A, String> {
        let beginning = self.beginning(cells);
        let name = self
            .text
            .lines()
            .find_map(|line| line.strip_prefix(beginning.as_str()))
            .ok_or_else(|| self.lacks(&beginning))?;
        A::NAMES
            .iter()
            .find_map(|&(known, answer)| (known == name).then_some(answer))
            .ok_or_else(|| format!("{}: unknown answer '{name}'", self.file))
    }

    /// The cells of a row, counted from the one with no cell set.
    pub(super) fn cells(&self, row: usize) -> Vec<bool> {
        (0..self.columns.len())
            .rev()
            .map(|place| row >> place & 1 == 1)
            .collect()
    }

    fn beginning(&self, cells: &[bool]) -> String {
        cells.iter().fold(self.section_name(), |line, &cell| {
            line + if cell { "1\t" } else { "0\t" }
        })
    }

    fn section_name(&self) -> String {
        match self.section {
            "" => String::new(),
            name => format!("{name}\t"),
        }
    }

    fn lacks(&self, beginning: &str) -> String {
        format!("{}: no line begins with {beginning:?}", self.file)
    }
}

/// Declares the cells of a section, or the answers of a table, under the names
/// that the table has for them.
macro_rules! decision {
    ($(#[$doc:meta])* $visible:vis answers $answer:ident {
        $($(#[$note:meta])* $variant:ident = $name:literal),+ $(,)?
    }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        $visible enum $answer { $($(#[$note])* $variant),+ }

        impl $crate::decisions::Answer for $answer {
            const NAMES: &'static [(&'static str, Self)] = &[$(($name, Self::$variant)),+];

            fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name),+
                }
            }
        }
    };
    ($(#[$doc:meta])* $visible:vis cells $cells:ident in $file:literal $($section:literal)? {
        $($(#[$note:meta])* $cell:ident),+ $(,)?
    } gives $answer:ty) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
        $visible struct $cells { $($(#[$note])* pub(crate) $cell: bool),+ }

        impl $cells {
            pub(crate) fn table() -> &'static $crate::decisions::Table<$answer> {
                static TABLE: $crate::decisions::Table<$answer> = $crate::decisions::Table::new(
                    (
                        $file,
                        include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/decisions/", $file)),
                    ),
                    concat!($($section)?),
                    &[$(stringify!($cell)),+],
                );
                &TABLE
            }

            /// An error names what the table lacks. No answer is made up.
            pub(crate) fn decide(self) -> Result<$answer, String> {
                Self::table().answer(&[$(self.$cell),+])
            }
        }
    };
}
pub(crate) use decision;
