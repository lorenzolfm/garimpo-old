macro_rules! shapes_of_one_value {
    ($($type:ty),+ $(,)?) => {
        $(impl database_runtime::Shape for $type {})+
    };
}

shapes_of_one_value!(
    crate::schema::sql_types::AdminEmailLowerBlindIndex,
    crate::schema::sql_types::AdminRecoveryCodeBlindIndex,
    crate::schema::sql_types::ArtifactKind,
    crate::schema::sql_types::ArtifactRelativePath,
    crate::schema::sql_types::CapacityUnit,
    crate::schema::sql_types::GitCommit,
    crate::schema::sql_types::KeyCheckBlindIndex,
    crate::schema::sql_types::NonEmptyText,
    crate::schema::sql_types::NonNegativeBigint,
    crate::schema::sql_types::NonNegativeInteger,
    crate::schema::sql_types::NonNegativeSmallint,
    crate::schema::sql_types::PositiveInteger,
    crate::schema::sql_types::PositiveSmallint,
    crate::schema::sql_types::ProjectSlug,
    crate::schema::sql_types::RunStatus,
    crate::schema::sql_types::RunTargetStatus,
    crate::schema::sql_types::SealedRegular,
    crate::schema::sql_types::SealedSensitive,
    crate::schema::sql_types::Sha256,
    crate::schema::sql_types::SlotStatus,
    crate::schema::sql_types::TargetName,
    crate::schema::sql_types::Tautology,
    crate::schema::sql_types::TestKind,
    crate::schema::sql_types::Uuidv7,
);
