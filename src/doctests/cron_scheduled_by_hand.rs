drop(garimpo::cron::Scheduled::<garimpo::cron::Schedule> {
    key: database::queries::cron_runs::Key::new("a-removed-cron"),
    _schedule: std::marker::PhantomData,
});
