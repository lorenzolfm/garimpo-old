pub const ACCEPT: &str = "application/json";

const ALERTS: &str =
    "/api/alertmanager/grafana/api/v2/alerts?active=true&silenced=false&inhibited=false";

#[derive(Debug)]
pub enum Error {
    Http(crate::sentinel::http::Error),
    Source(sentinel::sources::SourceError),
    Time(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(error) => write!(formatter, "grafana: {error}"),
            Self::Source(error) => write!(formatter, "grafana: {error}"),
            Self::Time(error) => write!(formatter, "grafana: time: {error}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<crate::sentinel::http::Error> for Error {
    fn from(error: crate::sentinel::http::Error) -> Self {
        Self::Http(error)
    }
}

impl From<sentinel::sources::SourceError> for Error {
    fn from(error: sentinel::sources::SourceError) -> Self {
        Self::Source(error)
    }
}

#[derive(Debug)]
pub struct Grafana {
    client: crate::sentinel::http::Client,
}

fn rfc3339(at: time::OffsetDateTime) -> Result<String, Error> {
    at.format(&time::format_description::well_known::Rfc3339)
        .map_err(|error| Error::Time(error.to_string()))
}

fn proxy(uid: &sentinel::config::DatasourceUid, rest: &str) -> String {
    format!("/api/datasources/proxy/uid/{}{rest}", uid.as_str())
}

impl Grafana {
    #[must_use]
    pub const fn new(client: crate::sentinel::http::Client) -> Self {
        Self { client }
    }

    pub async fn prometheus_instant(
        &self,
        uid: &sentinel::config::DatasourceUid,
        promql: &str,
        at: time::OffsetDateTime,
    ) -> Result<Vec<sentinel::sources::Sample>, Error> {
        let when = rfc3339(at)?;
        let query = crate::sentinel::http::query(&[("query", promql), ("time", &when)]);
        let response = self.client.get(&format!("{}?{query}", proxy(uid, "/api/v1/query"))).await?;
        Ok(sentinel::sources::parse_vector(&response.body)?)
    }

    pub async fn loki_instant(
        &self,
        uid: &sentinel::config::DatasourceUid,
        logql: &str,
        at: time::OffsetDateTime,
    ) -> Result<Vec<sentinel::sources::Sample>, Error> {
        let when = rfc3339(at)?;
        let query = crate::sentinel::http::query(&[("query", logql), ("time", &when)]);
        let path = format!("{}?{query}", proxy(uid, "/loki/api/v1/query"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_vector(&response.body)?)
    }

    pub async fn loki_lines(
        &self,
        uid: &sentinel::config::DatasourceUid,
        logql: &str,
        start: time::OffsetDateTime,
        end: time::OffsetDateTime,
        limit: u32,
    ) -> Result<Vec<sentinel::sources::LogLine>, Error> {
        let (from, to, limit) = (rfc3339(start)?, rfc3339(end)?, limit.to_string());
        let query = crate::sentinel::http::query(&[
            ("query", logql),
            ("start", &from),
            ("end", &to),
            ("limit", &limit),
            ("direction", "backward"),
        ]);
        let path = format!("{}?{query}", proxy(uid, "/loki/api/v1/query_range"));
        let response = self.client.get(&path).await?;
        Ok(sentinel::sources::parse_streams(&response.body)?)
    }

    pub async fn alerts(&self) -> Result<Vec<sentinel::sources::Alert>, Error> {
        let response = self.client.get(ALERTS).await?;
        Ok(sentinel::sources::parse_alerts(&response.body)?)
    }
}
