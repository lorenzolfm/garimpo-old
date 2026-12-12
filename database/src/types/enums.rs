use std::io::Write as _;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownEnumValue {
    enum_name: &'static str,
    value: String,
}

impl std::fmt::Display for UnknownEnumValue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "unknown {} value {:?}", self.enum_name, self.value)
    }
}

impl std::error::Error for UnknownEnumValue {}

trait PgEnum: Sized + Copy {
    const PG_NAME: &'static str;

    fn as_label(self) -> &'static str;

    fn from_label(text: &str) -> Option<Self>;
}

macro_rules! impl_pg_enum {
    ($name:ident, $sql:ident) => {
        impl $name {
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                self.label()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(self.label())
            }
        }

        impl std::str::FromStr for $name {
            type Err = UnknownEnumValue;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                <Self as PgEnum>::from_label(text).ok_or_else(|| UnknownEnumValue {
                    enum_name: <Self as PgEnum>::PG_NAME,
                    value: text.to_owned(),
                })
            }
        }

        impl diesel::serialize::ToSql<crate::schema::sql_types::$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                out.write_all(<Self as PgEnum>::as_label(*self).as_bytes())?;
                Ok(diesel::serialize::IsNull::No)
            }
        }

        impl diesel::deserialize::FromSql<crate::schema::sql_types::$sql, diesel::pg::Pg>
            for $name
        {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text = std::str::from_utf8(bytes.as_bytes())?;
                text.parse::<Self>().map_err(Into::into)
            }
        }
    };
}

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::TestKind)]
pub enum TestKind {
    Fuzz,
    Mutation,
}

impl TestKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Fuzz => "fuzz",
            Self::Mutation => "mutation",
        }
    }
}

impl PgEnum for TestKind {
    const PG_NAME: &'static str = "test_kind";

    fn as_label(self) -> &'static str {
        self.label()
    }

    fn from_label(text: &str) -> Option<Self> {
        match text {
            "fuzz" => Some(Self::Fuzz),
            "mutation" => Some(Self::Mutation),
            _ => None,
        }
    }
}

impl_pg_enum!(TestKind, TestKind);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::SlotStatus)]
pub enum SlotStatus {
    Scheduled,
    Active,
    Completed,
    Cancelled,
}

impl SlotStatus {
    const fn label(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }
}

impl PgEnum for SlotStatus {
    const PG_NAME: &'static str = "slot_status";

    fn as_label(self) -> &'static str {
        self.label()
    }

    fn from_label(text: &str) -> Option<Self> {
        match text {
            "scheduled" => Some(Self::Scheduled),
            "active" => Some(Self::Active),
            "completed" => Some(Self::Completed),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

impl_pg_enum!(SlotStatus, SlotStatus);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::RunStatus)]
pub enum RunStatus {
    Scheduled,
    Running,
    Stopping,
    Completed,
    Crashed,
    Incomplete,
    Preempted,
    Failed,
}

impl RunStatus {
    const fn label(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Running => "running",
            Self::Stopping => "stopping",
            Self::Completed => "completed",
            Self::Crashed => "crashed",
            Self::Incomplete => "incomplete",
            Self::Preempted => "preempted",
            Self::Failed => "failed",
        }
    }
}

impl PgEnum for RunStatus {
    const PG_NAME: &'static str = "run_status";

    fn as_label(self) -> &'static str {
        self.label()
    }

    fn from_label(text: &str) -> Option<Self> {
        match text {
            "scheduled" => Some(Self::Scheduled),
            "running" => Some(Self::Running),
            "stopping" => Some(Self::Stopping),
            "completed" => Some(Self::Completed),
            "crashed" => Some(Self::Crashed),
            "incomplete" => Some(Self::Incomplete),
            "preempted" => Some(Self::Preempted),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

impl_pg_enum!(RunStatus, RunStatus);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::RunTargetStatus)]
pub enum RunTargetStatus {
    Pending,
    Running,
    Completed,
    Crashed,
    Preempted,
    Skipped,
    Failed,
}

impl RunTargetStatus {
    const fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Crashed => "crashed",
            Self::Preempted => "preempted",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
        }
    }
}

impl PgEnum for RunTargetStatus {
    const PG_NAME: &'static str = "run_target_status";

    fn as_label(self) -> &'static str {
        self.label()
    }

    fn from_label(text: &str) -> Option<Self> {
        match text {
            "pending" => Some(Self::Pending),
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "crashed" => Some(Self::Crashed),
            "preempted" => Some(Self::Preempted),
            "skipped" => Some(Self::Skipped),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

impl_pg_enum!(RunTargetStatus, RunTargetStatus);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::ArtifactKind)]
pub enum ArtifactKind {
    Crash,
    CorpusSummary,
    MutationReport,
    Log,
}

impl ArtifactKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::CorpusSummary => "corpus_summary",
            Self::MutationReport => "mutation_report",
            Self::Log => "log",
        }
    }
}

impl PgEnum for ArtifactKind {
    const PG_NAME: &'static str = "artifact_kind";

    fn as_label(self) -> &'static str {
        self.label()
    }

    fn from_label(text: &str) -> Option<Self> {
        match text {
            "crash" => Some(Self::Crash),
            "corpus_summary" => Some(Self::CorpusSummary),
            "mutation_report" => Some(Self::MutationReport),
            "log" => Some(Self::Log),
            _ => None,
        }
    }
}

impl_pg_enum!(ArtifactKind, ArtifactKind);

#[cfg(test)]
mod tests {
    #[test]
    fn all_domain_enums_round_trip_labels_and_reject_unknown() {
        for value in [crate::types::enums::TestKind::Fuzz, crate::types::enums::TestKind::Mutation]
        {
            assert_eq!(value.as_str().parse::<crate::types::enums::TestKind>(), Ok(value));
            assert_eq!(value.to_string(), value.as_str());
        }
        assert!("unknown".parse::<crate::types::enums::TestKind>().is_err());

        for value in [
            crate::types::enums::SlotStatus::Scheduled,
            crate::types::enums::SlotStatus::Active,
            crate::types::enums::SlotStatus::Completed,
            crate::types::enums::SlotStatus::Cancelled,
        ] {
            assert_eq!(value.as_str().parse::<crate::types::enums::SlotStatus>(), Ok(value));
        }
        assert!("unknown".parse::<crate::types::enums::SlotStatus>().is_err());

        for value in [
            crate::types::enums::RunStatus::Scheduled,
            crate::types::enums::RunStatus::Running,
            crate::types::enums::RunStatus::Stopping,
            crate::types::enums::RunStatus::Completed,
            crate::types::enums::RunStatus::Crashed,
            crate::types::enums::RunStatus::Incomplete,
            crate::types::enums::RunStatus::Preempted,
            crate::types::enums::RunStatus::Failed,
        ] {
            assert_eq!(value.as_str().parse::<crate::types::enums::RunStatus>(), Ok(value));
        }
        assert!("unknown".parse::<crate::types::enums::RunStatus>().is_err());

        for value in [
            crate::types::enums::RunTargetStatus::Pending,
            crate::types::enums::RunTargetStatus::Running,
            crate::types::enums::RunTargetStatus::Completed,
            crate::types::enums::RunTargetStatus::Crashed,
            crate::types::enums::RunTargetStatus::Preempted,
            crate::types::enums::RunTargetStatus::Skipped,
            crate::types::enums::RunTargetStatus::Failed,
        ] {
            assert_eq!(value.as_str().parse::<crate::types::enums::RunTargetStatus>(), Ok(value));
        }
        assert!("unknown".parse::<crate::types::enums::RunTargetStatus>().is_err());

        for value in [
            crate::types::enums::ArtifactKind::Crash,
            crate::types::enums::ArtifactKind::CorpusSummary,
            crate::types::enums::ArtifactKind::MutationReport,
            crate::types::enums::ArtifactKind::Log,
        ] {
            assert_eq!(value.as_str().parse::<crate::types::enums::ArtifactKind>(), Ok(value));
        }
        assert!("unknown".parse::<crate::types::enums::ArtifactKind>().is_err());
    }
}
