pub mod admin;
mod whole;

struct Garimpo;

struct UnimplementedProjects;

struct UnimplementedSlots;

struct UnimplementedRuns;

#[tonic::async_trait]
impl crate::grpc::whole::public::GarimpoService for Garimpo {
    const PING_TRANSACTIONS: database::Budget = database::Budget::of(0);

    async fn ping(
        &self,
        _: tonic::Request<crate::grpc::whole::public::PingRequest>,
    ) -> Result<tonic::Response<crate::proto::PingResponse>, tonic::Status> {
        Ok(tonic::Response::new(crate::proto::PingResponse {
            message: features::ping::ping().to_owned(),
        }))
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::ProjectsService for UnimplementedProjects {
    const UPSERT_PROJECT_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const IMPORT_PROJECT_CONFIG_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const LIST_PROJECTS_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const GET_PROJECT_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const ARCHIVE_PROJECT_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const SET_TARGET_ENABLED_TRANSACTIONS: database::Budget = database::Budget::of(0);

    async fn upsert_project(
        &self,
        _: tonic::Request<crate::grpc::whole::public::UpsertProjectRequest>,
    ) -> Result<tonic::Response<crate::proto::UpsertProjectResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("ProjectsService.UpsertProject is not implemented"))
    }

    async fn import_project_config(
        &self,
        _: tonic::Request<crate::grpc::whole::public::ImportProjectConfigRequest>,
    ) -> Result<tonic::Response<crate::proto::ImportProjectConfigResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("ProjectsService.ImportProjectConfig is not implemented"))
    }

    async fn list_projects(
        &self,
        _: tonic::Request<crate::grpc::whole::public::ListProjectsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListProjectsResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("ProjectsService.ListProjects is not implemented"))
    }

    async fn get_project(
        &self,
        _: tonic::Request<crate::grpc::whole::public::GetProjectRequest>,
    ) -> Result<tonic::Response<crate::proto::GetProjectResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("ProjectsService.GetProject is not implemented"))
    }

    async fn archive_project(
        &self,
        _: tonic::Request<crate::grpc::whole::public::ArchiveProjectRequest>,
    ) -> Result<tonic::Response<crate::proto::ArchiveProjectResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("ProjectsService.ArchiveProject is not implemented"))
    }

    async fn set_target_enabled(
        &self,
        _: tonic::Request<crate::grpc::whole::public::SetTargetEnabledRequest>,
    ) -> Result<tonic::Response<crate::proto::SetTargetEnabledResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("ProjectsService.SetTargetEnabled is not implemented"))
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::SlotsService for UnimplementedSlots {
    const BOOK_SLOT_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const LIST_SLOTS_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const CANCEL_SLOT_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const GET_SCHEDULE_WINDOW_TRANSACTIONS: database::Budget = database::Budget::of(0);

    async fn book_slot(
        &self,
        _: tonic::Request<crate::grpc::whole::public::BookSlotRequest>,
    ) -> Result<tonic::Response<crate::proto::BookSlotResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("SlotsService.BookSlot is not implemented"))
    }

    async fn list_slots(
        &self,
        _: tonic::Request<crate::grpc::whole::public::ListSlotsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListSlotsResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("SlotsService.ListSlots is not implemented"))
    }

    async fn cancel_slot(
        &self,
        _: tonic::Request<crate::grpc::whole::public::CancelSlotRequest>,
    ) -> Result<tonic::Response<crate::proto::CancelSlotResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("SlotsService.CancelSlot is not implemented"))
    }

    async fn get_schedule_window(
        &self,
        _: tonic::Request<crate::grpc::whole::public::GetScheduleWindowRequest>,
    ) -> Result<tonic::Response<crate::proto::GetScheduleWindowResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("SlotsService.GetScheduleWindow is not implemented"))
    }
}

#[tonic::async_trait]
impl crate::grpc::whole::public::RunsService for UnimplementedRuns {
    const TRIGGER_RUN_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const CANCEL_RUN_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const LIST_RUNS_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const GET_RUN_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const LIST_ARTIFACTS_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const ACKNOWLEDGE_CRASH_TRANSACTIONS: database::Budget = database::Budget::of(0);
    const WATCH_RUNS_TRANSACTIONS: database::Budget = database::Budget::of(0);

    type WatchRunsStream =
        tonic::codegen::tokio_stream::Empty<Result<crate::proto::WatchRunsResponse, tonic::Status>>;

    async fn trigger_run(
        &self,
        _: tonic::Request<crate::grpc::whole::public::TriggerRunRequest>,
    ) -> Result<tonic::Response<crate::proto::TriggerRunResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("RunsService.TriggerRun is not implemented"))
    }

    async fn cancel_run(
        &self,
        _: tonic::Request<crate::grpc::whole::public::CancelRunRequest>,
    ) -> Result<tonic::Response<crate::proto::CancelRunResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("RunsService.CancelRun is not implemented"))
    }

    async fn list_runs(
        &self,
        _: tonic::Request<crate::grpc::whole::public::ListRunsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListRunsResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("RunsService.ListRuns is not implemented"))
    }

    async fn get_run(
        &self,
        _: tonic::Request<crate::grpc::whole::public::GetRunRequest>,
    ) -> Result<tonic::Response<crate::proto::GetRunResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("RunsService.GetRun is not implemented"))
    }

    async fn list_artifacts(
        &self,
        _: tonic::Request<crate::grpc::whole::public::ListArtifactsRequest>,
    ) -> Result<tonic::Response<crate::proto::ListArtifactsResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("RunsService.ListArtifacts is not implemented"))
    }

    async fn acknowledge_crash(
        &self,
        _: tonic::Request<crate::grpc::whole::public::AcknowledgeCrashRequest>,
    ) -> Result<tonic::Response<crate::proto::AcknowledgeCrashResponse>, tonic::Status> {
        Err(tonic::Status::unimplemented("RunsService.AcknowledgeCrash is not implemented"))
    }

    async fn watch_runs(
        &self,
        _: tonic::Request<crate::grpc::whole::public::WatchRunsRequest>,
    ) -> Result<tonic::Response<Self::WatchRunsStream>, tonic::Status> {
        Err(tonic::Status::unimplemented("RunsService.WatchRuns is not implemented"))
    }
}

impl From<crate::parse::FieldError> for tonic::Status {
    fn from(error: crate::parse::FieldError) -> Self {
        Self::invalid_argument(error.to_string())
    }
}

fn database_status(error: &database::Error) -> tonic::Status {
    tracing::error!(%error, "database error");
    let failure = crate::failure::DatabaseFailure::classify(error);
    let message = failure.message();
    match failure {
        crate::failure::DatabaseFailure::Unavailable => tonic::Status::unavailable(message),
        crate::failure::DatabaseFailure::Conflicted => tonic::Status::aborted(message),
        crate::failure::DatabaseFailure::CommitUnknown => tonic::Status::unknown(message),
        crate::failure::DatabaseFailure::Internal => tonic::Status::internal(message),
    }
}

#[must_use]
pub fn routes(_state: crate::state::AppState) -> tonic::service::Routes {
    crate::grpc::whole::public::routes(
        Garimpo,
        UnimplementedProjects,
        UnimplementedSlots,
        UnimplementedRuns,
    )
}

#[cfg(test)]
mod tests {
    fn refused(kind: diesel::result::DatabaseErrorKind) -> diesel::result::Error {
        diesel::result::Error::DatabaseError(kind, Box::new("refused on table crons".to_owned()))
    }

    #[test]
    fn a_database_error_is_a_code_for_what_the_client_can_do_and_says_no_more() {
        let cases = [
            (
                database::Error::Pool(database::PoolError::Timeout(
                    deadpool::managed::TimeoutType::Wait,
                )),
                tonic::Code::Unavailable,
            ),
            (
                database::Error::Query(refused(
                    diesel::result::DatabaseErrorKind::SerializationFailure,
                )),
                tonic::Code::Aborted,
            ),
            (
                database::Error::Aborted(diesel::result::DatabaseErrorKind::SerializationFailure),
                tonic::Code::Aborted,
            ),
            (
                database::Error::CommitUnknown(refused(
                    diesel::result::DatabaseErrorKind::UniqueViolation,
                )),
                tonic::Code::Unknown,
            ),
            (
                database::Error::Query(refused(diesel::result::DatabaseErrorKind::UniqueViolation)),
                tonic::Code::Internal,
            ),
            (
                database::Error::Aborted(diesel::result::DatabaseErrorKind::UniqueViolation),
                tonic::Code::Internal,
            ),
            (
                database::Error::RowCount { expected: 1..=1, found: database::Found::Exactly(0) },
                tonic::Code::Internal,
            ),
            (
                database::Error::RowCount { expected: 0..=1, found: database::Found::PastMax },
                tonic::Code::Internal,
            ),
        ];

        for (error, code) in cases {
            let status = crate::grpc::database_status(&error);

            assert_eq!(status.code(), code, "{error}");
            assert!(!status.message().contains("crons"), "{error}: {}", status.message());
            assert!(status.details().is_empty(), "{error}");
        }
    }
}
