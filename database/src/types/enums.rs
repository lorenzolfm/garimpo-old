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

macro_rules! impl_pg_enum {
    ($name:ident as $pg_name:literal over $sql:ident) => {
        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = UnknownEnumValue;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|variant| variant.as_str() == text)
                    .ok_or_else(|| UnknownEnumValue { enum_name: $pg_name, value: text.to_owned() })
            }
        }

        impl diesel::serialize::ToSql<crate::schema::sql_types::$sql, diesel::pg::Pg> for $name {
            fn to_sql<'bytes>(
                &'bytes self,
                out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
            ) -> diesel::serialize::Result {
                std::io::Write::write_all(out, self.as_str().as_bytes())?;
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
    const ALL: &[Self] = &[Self::Fuzz, Self::Mutation];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fuzz => "fuzz",
            Self::Mutation => "mutation",
        }
    }
}

impl_pg_enum!(TestKind as "test_kind" over TestKind);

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
    const ALL: &[Self] = &[Self::Scheduled, Self::Active, Self::Completed, Self::Cancelled];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
        }
    }
}

impl_pg_enum!(SlotStatus as "slot_status" over SlotStatus);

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
    const ALL: &[Self] = &[
        Self::Scheduled,
        Self::Running,
        Self::Stopping,
        Self::Completed,
        Self::Crashed,
        Self::Incomplete,
        Self::Preempted,
        Self::Failed,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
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

impl_pg_enum!(RunStatus as "run_status" over RunStatus);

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
    const ALL: &[Self] = &[
        Self::Pending,
        Self::Running,
        Self::Completed,
        Self::Crashed,
        Self::Preempted,
        Self::Skipped,
        Self::Failed,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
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

impl_pg_enum!(RunTargetStatus as "run_target_status" over RunTargetStatus);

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
    const ALL: &[Self] = &[Self::Crash, Self::CorpusSummary, Self::MutationReport, Self::Log];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Crash => "crash",
            Self::CorpusSummary => "corpus_summary",
            Self::MutationReport => "mutation_report",
            Self::Log => "log",
        }
    }
}

impl_pg_enum!(ArtifactKind as "artifact_kind" over ArtifactKind);

#[cfg(test)]
mod tests {
    #[test]
    fn all_domain_enums_round_trip_labels_and_reject_unknown() {
        for value in [crate::types::enums::TestKind::Fuzz, crate::types::enums::TestKind::Mutation]
        {
            assert_eq!(value.as_str().parse::<crate::types::enums::TestKind>(), Ok(value));
            assert_eq!(value.to_string(), value.as_str());
        }
        assert_eq!(
            "unknown".parse::<crate::types::enums::TestKind>().unwrap_err().to_string(),
            "unknown test_kind value \"unknown\""
        );

        for value in [
            crate::types::enums::SlotStatus::Scheduled,
            crate::types::enums::SlotStatus::Active,
            crate::types::enums::SlotStatus::Completed,
            crate::types::enums::SlotStatus::Cancelled,
        ] {
            assert_eq!(value.as_str().parse::<crate::types::enums::SlotStatus>(), Ok(value));
            assert_eq!(value.to_string(), value.as_str());
        }
        assert_eq!(
            "unknown".parse::<crate::types::enums::SlotStatus>().unwrap_err().to_string(),
            "unknown slot_status value \"unknown\""
        );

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
            assert_eq!(value.to_string(), value.as_str());
        }
        assert_eq!(
            "unknown".parse::<crate::types::enums::RunStatus>().unwrap_err().to_string(),
            "unknown run_status value \"unknown\""
        );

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
            assert_eq!(value.to_string(), value.as_str());
        }
        assert_eq!(
            "unknown".parse::<crate::types::enums::RunTargetStatus>().unwrap_err().to_string(),
            "unknown run_target_status value \"unknown\""
        );

        for value in [
            crate::types::enums::ArtifactKind::Crash,
            crate::types::enums::ArtifactKind::CorpusSummary,
            crate::types::enums::ArtifactKind::MutationReport,
            crate::types::enums::ArtifactKind::Log,
        ] {
            assert_eq!(value.as_str().parse::<crate::types::enums::ArtifactKind>(), Ok(value));
            assert_eq!(value.to_string(), value.as_str());
        }
        assert_eq!(
            "unknown".parse::<crate::types::enums::ArtifactKind>().unwrap_err().to_string(),
            "unknown artifact_kind value \"unknown\""
        );
    }
}
