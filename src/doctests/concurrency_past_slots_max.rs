const PAST: garimpo::outbox::Concurrency =
    garimpo::outbox::Concurrency::concurrent(garimpo::outbox::SLOTS_MAX + 1);
