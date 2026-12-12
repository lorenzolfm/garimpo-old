#[derive(serde::Serialize, serde::Deserialize)]
struct Sample;

impl garimpo::outbox::Message for Sample {
    const ADDRESS: garimpo::outbox::Address = garimpo::outbox::Address::new("sample");
    const KIND: garimpo::outbox::Kind = garimpo::outbox::Kind::Lasting;
    const CONCURRENCY: garimpo::outbox::Concurrency =
        garimpo::outbox::Concurrency::concurrent(garimpo::outbox::SLOTS_MAX);
}

impl garimpo::outbox::Outside for Sample {
    const TRANSACTIONS: database::Budget = database::Budget::of(0);

    fn handle(
        _: garimpo::outbox::Context,
        _: garimpo::outbox::MessageId,
        _: Self,
    ) -> impl Future<Output = Result<(), garimpo::outbox::Error>> {
        std::future::ready(Ok(()))
    }
}

const _: garimpo::outbox::Handler = garimpo::outbox::Handler::outside::<Sample>();
