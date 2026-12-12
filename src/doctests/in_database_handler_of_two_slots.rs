#[derive(serde::Serialize, serde::Deserialize)]
struct Sample;

impl garimpo::outbox::Message for Sample {
    const ADDRESS: garimpo::outbox::Address = garimpo::outbox::Address::new("sample");
    const KIND: garimpo::outbox::Kind = garimpo::outbox::Kind::Lasting;
    const CONCURRENCY: garimpo::outbox::Concurrency =
        garimpo::outbox::Concurrency::concurrent(2);
}

impl garimpo::outbox::InDatabase for Sample {
    fn handle(
        _: &mut database::WriteConnection<'_>,
        _: garimpo::outbox::MessageId,
        _: &Self,
    ) -> impl Future<Output = Result<(), database::Error>> {
        std::future::ready(Ok(()))
    }
}

const _: garimpo::outbox::Handler = garimpo::outbox::Handler::in_database::<Sample>();
