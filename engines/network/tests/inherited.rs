#![cfg(any(unix, windows))]
mod support;
use std::sync::Arc;
use url::Url;
use wega_network::{Broker, Policy, Remote};

#[test]
fn inherited_sessions_reuse_bounded_channels_and_cannot_fall_back_to_tcp() {
    let broker = Broker::new().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let session = broker
        .open_bound_session(
            directory.path().into(),
            Policy {
                allow_loopback: true,
                ..Default::default()
            },
        )
        .unwrap();
    let channels = session.inherited_channels(4).unwrap();
    assert!(session.inherited_channels(1).is_err());
    let (address, token) = session.endpoint();
    let remote = Arc::new(Remote::inherited(channels, token.clone(), session.identity()).unwrap());
    let url = support::documents(&[(&session, remote.as_ref())]);
    remote
        .cookie_set(&url, "channel=owned; Path=/", true)
        .unwrap();
    let mut tasks = Vec::new();
    for _ in 0..8 {
        let remote = remote.clone();
        let url = url.clone();
        tasks.push(std::thread::spawn(move || {
            for _ in 0..10 {
                assert_eq!(remote.cookie_get(&url, true).unwrap(), "channel=owned");
            }
        }));
    }
    for task in tasks {
        task.join().unwrap();
    }
    assert!(
        Remote::bound(&address, token, session.identity())
            .unwrap()
            .cookie_get(&url, true)
            .unwrap_err()
            .contains("endpoint/session mismatch")
    );
    session.revoke();
    assert!(remote.cookie_get(&url, true).is_err());
    assert!(
        remote.cookie_get(&url, true).is_err(),
        "Closed inherited channels must never reconnect via TCP"
    );
}

#[test]
fn a_stolen_token_cannot_change_the_session_owning_an_inherited_endpoint() {
    let broker = Broker::new().unwrap();
    let first_dir = tempfile::tempdir().unwrap();
    let second_dir = tempfile::tempdir().unwrap();
    let first = broker
        .open_bound_session(
            first_dir.path().into(),
            Policy {
                allow_loopback: true,
                ..Default::default()
            },
        )
        .unwrap();
    let second = broker
        .open_bound_session(
            second_dir.path().into(),
            Policy {
                allow_loopback: true,
                ..Default::default()
            },
        )
        .unwrap();
    let first_channels = first.inherited_channels(1).unwrap();
    let (_, stolen) = second.endpoint();
    let forged = Remote::inherited(first_channels, stolen, second.identity()).unwrap();
    let url = Url::parse("https://channel.example/").unwrap();
    let error = forged.cookie_set(&url, "foreign=denied", true).unwrap_err();
    assert!(error.contains("endpoint/session mismatch"), "{error}");
    assert_eq!(
        forged.cookie_set(&url, "foreign=denied", true).unwrap_err(),
        "Inherited broker channels are closed",
        "Rejected channels must not retry or fall back to TCP"
    );
    let second_channels = second.inherited_channels(1).unwrap();
    let (_, token) = second.endpoint();
    let valid = Remote::inherited(second_channels, token, second.identity()).unwrap();
    let url = support::documents(&[(&second, &valid)]);
    assert_eq!(valid.cookie_get(&url, true).unwrap(), "");
}

/// Leaving a page withdraws its authority at once, but its scripts still run until the next one
/// arrives. What they ask for then is refused without using up the tab's channels.
#[test]
fn late_requests_of_a_page_being_left_keep_the_channels_open() {
    let broker = Broker::new().unwrap();
    let directory = tempfile::tempdir().unwrap();
    let session = broker
        .open_bound_session(
            directory.path().into(),
            Policy {
                allow_loopback: true,
                ..Default::default()
            },
        )
        .unwrap();
    let channels = session.inherited_channels(1).unwrap();
    let (_, token) = session.endpoint();
    let remote = Remote::inherited(channels, token, session.identity()).unwrap();
    let url = support::documents(&[(&session, &remote)]);
    session.begin_navigation(&url.join("/next").unwrap());
    let beacon = wega_network::Request {
        method: "POST".into(),
        initiator: Some(url.clone()),
        top_level: false,
        destination: wega_network::ResourceDestination::Fetch,
        body: vec![7; 100_000],
        ..wega_network::Request::get(&url.join("/beacon").unwrap(), 4096)
    };
    for _ in 0..3 {
        assert_eq!(
            remote.fetch(&beacon).unwrap_err(),
            "No document fetch authority"
        );
        assert_eq!(
            remote.cookie_get(&url, true).unwrap_err(),
            "No document cookie authority"
        );
    }
    // The same channel still loads a page.
    let url = support::documents(&[(&session, &remote)]);
    assert_eq!(remote.cookie_get(&url, true).unwrap(), "");
}
