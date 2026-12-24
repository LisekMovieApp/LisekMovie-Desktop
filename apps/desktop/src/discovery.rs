//! Listening for servers on the local network (mDNS) while the "add server"
//! page is open. Networks that block multicast just never report a server.

use iced::Subscription;
use iced::futures::{SinkExt, Stream};
use mdns_sd::{ServiceDaemon, ServiceEvent};

use lisek_core::discovery::{Announcement, SERVICE_TYPE};

/// Most announcements read per visit of the page: a noisy network must not
/// make the app ask addresses without end.
const MAX_ANNOUNCEMENTS: usize = 50;

/// Announcements as they come in. The search ends with the subscription.
pub fn subscription() -> Subscription<Announcement> {
    Subscription::run(listen)
}

/// Stops the search and its thread when dropped.
struct Search(ServiceDaemon);

impl Drop for Search {
    fn drop(&mut self) {
        let _ = self.0.shutdown();
    }
}

fn listen() -> impl Stream<Item = Announcement> {
    iced::stream::channel(8, async |mut out| {
        let started = ServiceDaemon::new().and_then(|daemon| {
            let events = daemon.browse(SERVICE_TYPE)?;
            Ok((Search(daemon), events))
        });
        let (_search, events) = match started {
            Ok(started) => started,
            Err(error) => {
                tracing::info!(%error, "searching the local network is not available");
                return;
            }
        };
        let mut read = 0;
        while let Ok(event) = events.recv_async().await {
            let ServiceEvent::ServiceResolved(service) = event else {
                continue;
            };
            let instance = service.fullname.split("._lisek._tcp").next().unwrap_or("");
            let ips = service.addresses.iter().map(|ip| ip.to_ip_addr());
            let txt = |key: &str| service.txt_properties.get_property_val_str(key);
            if let Some(found) = Announcement::read(instance, ips, service.port, txt)
                && out.send(found).await.is_err()
            {
                return;
            }
            read += 1;
            if read >= MAX_ANNOUNCEMENTS {
                return;
            }
        }
    })
}
