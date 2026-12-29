#![allow(dead_code,unused_macros,unused_imports)]
mod background; pub mod calls; mod lang;
mod settings{ pub fn config_dir()->std::path::PathBuf{".".into()}
#[derive(PartialEq)] pub enum OnCall{Ask,Record,Nothing}
pub struct Settings{pub on_call:OnCall,pub record_always:Vec<String>,pub use_calendar:bool}}
mod bus{ pub enum AppEvent{Call(Option<crate::calls::Call>),CallsUnavailable(Option<String>),TitlesAllowed(bool),CalendarAllowed(bool)}
#[derive(Clone)] pub struct Bus{tx:std::sync::mpsc::Sender<AppEvent>} impl Bus{pub fn send(&self,e:AppEvent){let _=self.tx.send(e);}}
fn ask_for_calendar(bus: &Bus) { let bus = bus.clone();
 #[cfg(target_os="macos")] crate::calls::calendar::ask(move |allowed| bus.send(AppEvent::CalendarAllowed(allowed))); }}
