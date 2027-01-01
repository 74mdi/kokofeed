use std::collections::HashMap;
use std::sync::Arc;

use iced::widget::text::Span;
use iced::widget::{
    button, column, container, rich_text, row, scrollable, text, text_input, Column,
};
use iced::{Element, Length, Subscription, Task};
use kokofeed_core::{AccountBook, Entropy, Hub, Interaction, Outgoing, Relation, SearchPage};
use kokofeed_design::{Density, FontChoice, Preset, Theme};
use kokofeed_http::NativeTransport;
use kokofeed_model::{
    Account, AccountId, Block, FeedKind, FeedPage, Inline, Network, Notification, NotificationKind,
    Post, Profile, ProfileView, ProfileViewer, RemoteId, RichText, Thread, ThreadNode, ThreadReply,
};

use crate::keystore::Keystore;
use crate::prefs::{default_theme_path, Prefs};
use crate::signin::{self, Finished};
use crate::theme::{color, iced_theme};

type SharedHub = Arc<Hub<NativeTransport, Box<dyn kokofeed_core::SecretStore>>>;

struct OsEntropy;

impl Entropy for OsEntropy {
    fn fill(&self, bytes: &mut [u8]) {
        // The operating system's generator does not fail on supported systems. If it did, the
        // proof ids would be predictable, so refuse to continue rather than send them.
        if getrandom::fill(bytes).is_err() {
            std::process::abort();
        }
    }
}

#[derive(Debug, Clone)]
pub struct HomeData {
    items: Vec<(AccountId, Post)>,
    cursors: HashMap<AccountId, String>,
    problems: Vec<String>,
}

/// What went wrong on a sign-in, and whether the keystore rather than the account was the cause.
///
/// The keystore is a fact about the machine, not news about one attempt, so it is kept apart from
/// the message line and drawn on its own line above it.
#[derive(Debug, Clone)]
pub struct SignInFailure {
    message: String,
    store: bool,
}

impl SignInFailure {
    /// A failure that is only news about this attempt.
    fn plain(message: String) -> Self {
        Self {
            message,
            store: false,
        }
    }

    /// Reads a core failure, keeping the keystore case for the standing line.
    fn from_core(e: &kokofeed_core::CoreError) -> Self {
        let store = matches!(e, kokofeed_core::CoreError::Secrets(_));
        if let kokofeed_core::CoreError::Secrets(detail) = e {
            eprintln!("kokofeed: the system keystore did not answer: {detail}");
        }
        Self {
            message: plain_problem(e),
            store,
        }
    }
}

/// The line a standing failure keeps. Nothing that writes the message line can touch it, and only
/// a keystore call that works takes it down.
#[derive(Debug, Default)]
struct StoreNotice {
    sentence: Option<String>,
}

impl StoreNotice {
    /// The words a person reads. It names what to start, because a component they have never
    /// heard of is not something they can act on.
    const WORDS: &'static str = "Kokofeed keeps sign-ins in the system keyring, and it did not \
answer, so this sign-in cannot be saved. Start one (gnome-keyring or KWallet on Linux) and try \
again.";

    fn raised(&mut self) {
        self.sentence = Some(Self::WORDS.to_owned());
    }

    /// A keystore call worked, so the line goes.
    fn cleared(&mut self) {
        self.sentence = None;
    }

    fn words(&self) -> Option<&str> {
        self.sentence.as_deref()
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Ready(Result<Vec<Account>, SignInFailure>),
    Pick(Network),
    Input(String),
    SignIn,
    SignedIn(Result<Vec<Account>, SignInFailure>),
    UseFileStore,
    AddAccount,
    Refresh,
    Older,
    Home(Result<Box<HomeData>, String>, bool),
    Act(Slot, Interaction),
    Acted(Slot, Result<Box<Post>, String>),
    OpenThread(usize),
    Thread(Result<Box<Thread>, String>),
    CloseThread,
    SearchInput(String),
    Search,
    Searched(Result<Box<SearchPage>, String>),
    OpenProfile(Box<Profile>),
    ProfileLoaded(Result<Box<LoadedProfile>, String>),
    ProfileTab(ProfileView),
    MoreProfile,
    MoreProfileLoaded(Result<Box<FeedPage>, String>),
    Relate(Relation),
    Related(Result<ProfileViewer, String>),
    CloseProfile,
    Draft(String),
    Publish,
    Published(Result<String, String>),
    Notifications,
    NotificationsLoaded(Result<Box<NotificationsPage>, String>),
    MoreNotifications,
    MoreNotificationsLoaded(Result<Box<NotificationsPage>, String>),
    CloseNotifications,
    LikedBy(Slot),
    LikedByLoaded(Result<Box<PeoplePage>, String>),
    MoreLikedBy,
    MoreLikedByLoaded(Result<Box<PeoplePage>, String>),
    CloseLikedBy,
    StartReply(Slot),
    ReplyText(String),
    SendReply,
    Replied(Result<String, String>),
    /// One tick, owed only while a reply has gone out and the thread has not been asked a second
    /// time for it.
    CatchUp,
    CancelReply,
    Activate(AccountId),
    AskRemove(AccountId),
    KeepAccount,
    Remove(AccountId),
    Removed(Result<Vec<Account>, String>),
    Theme(String),
    Accent(Option<String>),
    Shape(String),
    Font(String),
    ThemePath(String),
    ExportTheme,
    ImportTheme,
    ClearTheme,
    ToggleErrorDetails,
}

/// Where a post's buttons belong: a position in the home list, or a position in the thread the
/// window is showing. An index means the same thing in both, a place in the list being drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Home(usize),
    Thread(usize),
    Search(usize),
    Profile(usize),
}

/// What a profile lookup answers with: the person as the server sees them now, their posts, and
/// the cursor for the next page of those posts.
#[derive(Debug, Clone)]
pub struct LoadedProfile {
    profile: Profile,
    /// The tab this answer belongs to. Two tabs can be in flight at once, and the slower answer
    /// must not draw itself under the tab the person has since pressed.
    view: ProfileView,
    posts: Vec<Post>,
    cursor: Option<String>,
}

/// The profile the window is showing: whose account is looking, the person, and their posts.
#[derive(Debug, Clone)]
struct OpenProfile {
    account: AccountId,
    profile: Profile,
    /// Which of this person's lists the window is showing. It outlives a refresh, so reloading
    /// the profile does not put the window back on Posts without being asked.
    view: ProfileView,
    posts: Vec<Post>,
    cursor: Option<String>,
    loading: bool,
}

/// A page of notifications and the cursor for the next one.
#[derive(Debug, Clone)]
pub struct NotificationsPage {
    items: Vec<Notification>,
    cursor: Option<String>,
}

/// A page of people and the cursor for the next one.
#[derive(Debug, Clone)]
pub struct PeoplePage {
    people: Vec<Profile>,
    cursor: Option<String>,
}

/// The people who liked one post: what the list is about, who came back, where to continue, and
/// whether a request is out.
#[derive(Debug, Clone)]
struct OpenLikedBy {
    heading: String,
    people: Vec<Profile>,
    cursor: Option<String>,
    loading: bool,
}

/// The notifications the window is showing: what came back, where to continue, and whether a
/// request is out.
#[derive(Debug, Clone)]
struct OpenNotifications {
    items: Vec<Notification>,
    cursor: Option<String>,
    loading: bool,
}

/// A reply being written: the account that will send it, the post it answers, what has been
/// typed, and whether it is on its way.
#[derive(Debug, Clone)]
struct ReplyDraft {
    account: AccountId,
    post: Post,
    text: String,
    sending: bool,
}

/// A reply that has gone out and has not been seen in the thread yet.
#[derive(Debug, Clone)]
struct SentReply {
    id: RemoteId,
    /// Whether the one re-ask has been made. A thread answer that still does not hold the reply
    /// after that is answered with a sentence, not with another ask.
    reasked: bool,
}

/// What a thread answer means for a reply that has just gone out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CatchUp {
    /// Nothing is outstanding, or the thread holds the reply.
    Nothing,
    /// The one re-ask is still owed.
    AskAgain,
    /// The re-ask has been made and the thread still does not hold it.
    SayIt,
}

fn catch_up(sent: Option<&SentReply>, shown: bool) -> CatchUp {
    match sent {
        None => CatchUp::Nothing,
        Some(_) if shown => CatchUp::Nothing,
        Some(sent) if sent.reasked => CatchUp::SayIt,
        Some(_) => CatchUp::AskAgain,
    }
}

/// The thread the window is showing: the account it came from, the post that was opened, and every
/// post in the conversation in reading order with its depth, so a reply draws under the post it
/// answers.
struct OpenThread {
    account: AccountId,
    focus: Post,
    flat: Vec<(u8, ThreadNode)>,
    loading: bool,
}

/// What a problem is about.
///
/// A success clears the line it belongs to and leaves every other line alone: a timeline that
/// loads must not wipe the sentence about a post that did not publish. The kind comes from the
/// message that carried the failure, never from what the sentence happens to say.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ProblemKind {
    /// Starting up: no hub, or a store that would not open.
    Startup,
    /// Reading, removing or writing the account list.
    Accounts,
    /// The sign-in form, and the way out to a file the person keeps.
    SignIn,
    /// The home timeline and its paging.
    Timeline,
    /// A like or a boost on a post.
    Action,
    /// A thread and the posts in it.
    Thread,
    /// A search and the results it returns.
    Search,
    /// A profile, its posts, and the follow button on it.
    Profile,
    /// The notifications list and its paging.
    Notifications,
    /// The people who liked one post, and its paging.
    LikedBy,
    /// Publishing a post.
    Publish,
    /// The look: a theme file, the appearance settings.
    Settings,
}

struct Problem {
    kind: ProblemKind,
    text: String,
}

/// The one line the window complains with, and what it is about.
#[derive(Default)]
struct ProblemLine {
    problem: Option<Problem>,
    /// Whether the technical detail under the sentence is showing.
    open: bool,
}

impl ProblemLine {
    /// The line for a failure that happened before the window could draw.
    fn at_start(text: Option<String>) -> ProblemLine {
        match text {
            Some(text) => ProblemLine {
                problem: Some(Problem {
                    kind: ProblemKind::Startup,
                    text,
                }),
                open: false,
            },
            None => ProblemLine::default(),
        }
    }

    /// Replaces what the window is complaining about, and folds the detail back up so a new
    /// failure never arrives with the last one's detail already open.
    fn raise(&mut self, kind: ProblemKind, text: impl Into<String>) {
        self.problem = Some(Problem {
            kind,
            text: text.into(),
        });
        self.open = false;
    }

    /// Clears the line when it belongs to this kind, and leaves any other line standing.
    fn clear(&mut self, kind: ProblemKind) {
        if self
            .problem
            .as_ref()
            .is_some_and(|problem| problem.kind == kind)
        {
            self.problem = None;
            self.open = false;
        }
    }

    fn words(&self) -> Option<&str> {
        self.problem.as_ref().map(|problem| problem.text.as_str())
    }

    /// Whether the line standing is about this kind. The window asks this before it says a list
    /// is empty: a load that failed says nothing about whether there was anything to show.
    fn about(&self, kind: ProblemKind) -> bool {
        self.problem
            .as_ref()
            .is_some_and(|problem| problem.kind == kind)
    }

    fn is_open(&self) -> bool {
        self.open
    }

    fn toggle(&mut self) {
        self.open = !self.open;
    }
}

pub struct App {
    hub: Option<SharedHub>,
    prefs: Prefs,
    theme: Theme,
    theme_path: String,
    notice: Option<String>,
    accounts: Vec<Account>,
    /// The account the window acts as: the one the timeline, the composer and every request
    /// belong to. Pressing an account's label chooses it, and the choice outlives a restart.
    active: Option<AccountId>,
    /// Text typed under an account and not posted yet, kept per account so that switching away
    /// and back returns the draft to the account it was written for.
    drafts: HashMap<AccountId, String>,
    /// The account whose removal the person has asked for and not yet confirmed. Removal is its
    /// own control and asks first, because an account's sign-in cannot be recovered from here.
    confirm_remove: Option<AccountId>,
    adding: bool,
    network: Network,
    input: String,
    busy: bool,
    draft: String,
    posting: bool,
    /// The people who liked one post, if the window is showing them.
    liked_by: Option<OpenLikedBy>,
    /// The account and post the list above belongs to, so paging asks about the same one.
    liked_by_post: Option<(AccountId, Post)>,
    /// The notifications the window is showing, if it is showing them. A page is kept whole so
    /// that paging appends to what is on screen instead of replacing it.
    notifications: Option<OpenNotifications>,
    /// The reply being written, if any. Kept apart from the draft above, so opening a reply does
    /// not throw away something already written to post on its own.
    reply: Option<ReplyDraft>,
    /// The reply that has just gone out and that the thread on screen does not hold yet. The
    /// server's own thread answer can lag behind the post it has just accepted, and a thread drawn
    /// without the reply reads as a reply that went nowhere. One re-ask is owed while it is
    /// outstanding, and after that the window says so rather than asking again.
    sent_reply: Option<SentReply>,
    items: Vec<(AccountId, Post)>,
    cursors: HashMap<AccountId, String>,
    problems: Vec<String>,
    thread: Option<OpenThread>,
    search: String,
    results: Option<SearchPage>,
    /// The query that produced the page above. A page is only drawn while the field still holds
    /// that query, so an answer can never outlive the text that asked for it.
    results_for: String,
    profile: Option<OpenProfile>,
    problem: ProblemLine,
    store: StoreNotice,
}

/// The search page the window draws, or none while the field is not holding the query that
/// produced it. Emptying the field is not searching, so the timeline shows; typing a different
/// query never shows the previous answer.
fn shown_page<'a>(
    search: &str,
    results_for: &str,
    results: Option<&'a SearchPage>,
) -> Option<&'a SearchPage> {
    let query = search.trim();
    if query.is_empty() || query != results_for.trim() {
        return None;
    }
    results
}

/// Whether a search answer holds nothing the window can draw. A hashtag answer is not nothing:
/// the server found something, and saying "nothing found" over it is the window claiming to know
/// more than it does.
fn nothing_found(page: &SearchPage) -> bool {
    page.people.is_empty() && page.posts.is_empty() && page.hashtags.is_empty()
}

fn build_hub(file_store: bool) -> Result<SharedHub, String> {
    let transport = NativeTransport::new().map_err(|e| e.to_string())?;
    // The Bluesky client id and redirect are set per sign-in. This one only names the app
    // when an old session needs refreshing.
    let app = kokofeed_atproto::OAuthClient {
        client_id: "https://kokofeed.pages.dev/oauth/client-metadata-desktop.json".to_owned(),
        redirect_uri: "http://127.0.0.1/oauth/callback".to_owned(),
    };
    // A machine whose keystore does not answer cannot save a sign-in at all, so the one way out
    // is a file the person chose to keep, in plain text, readable by anything running as them.
    let book: AccountBook<Box<dyn kokofeed_core::SecretStore>> = if file_store {
        let path = crate::prefs::file_store_path()
            .ok_or_else(|| "there is nowhere on this machine to keep that file".to_owned())?;
        AccountBook::new(Box::new(
            kokofeed_core::FileSecrets::open(path).map_err(|e| e.to_string())?,
        ))
    } else {
        AccountBook::new(Box::new(Keystore::new()))
    };
    Ok(Arc::new(Hub::new(
        transport,
        book,
        Arc::new(OsEntropy),
        signin::USER_AGENT,
        app,
    )))
}

impl App {
    pub fn boot() -> (App, Task<Message>) {
        let prefs = Prefs::load();
        let theme = theme_for(&prefs);
        let (hub, error) = match build_hub(prefs.file_store) {
            Ok(h) => (Some(h), None),
            Err(e) => (None, Some(e)),
        };
        let task = match &hub {
            Some(h) => {
                let hub = Arc::clone(h);
                Task::perform(
                    async move { hub.book().list().map_err(|e| SignInFailure::from_core(&e)) },
                    Message::Ready,
                )
            }
            None => Task::none(),
        };
        (
            App {
                hub,
                prefs,
                theme,
                theme_path: default_theme_path(),
                notice: None,
                accounts: Vec::new(),
                active: None,
                drafts: HashMap::new(),
                confirm_remove: None,
                adding: false,
                network: Network::Bluesky,
                input: String::new(),
                busy: false,
                draft: String::new(),
                posting: false,
                liked_by: None,
                liked_by_post: None,
                notifications: None,
                reply: None,
                sent_reply: None,
                items: Vec::new(),
                cursors: HashMap::new(),
                problems: Vec::new(),
                thread: None,
                search: String::new(),
                results: None,
                results_for: String::new(),
                profile: None,
                problem: ProblemLine::at_start(error),
                store: StoreNotice::default(),
            },
            task,
        )
    }

    pub fn theme(&self) -> iced::Theme {
        iced_theme(&self.theme)
    }

    fn fetch(&self, more: bool) -> Task<Message> {
        let (Some(hub), Some(account)) = (
            self.hub.clone(),
            self.active_account().map(|a| a.id.clone()),
        ) else {
            return Task::none();
        };
        let cursor = if more {
            self.cursors.get(&account).cloned()
        } else {
            None
        };
        Task::perform(
            async move {
                let page = hub
                    .fetch(&account, &FeedKind::Home, cursor.as_deref())
                    .await
                    .map_err(|e| e.to_string())?;
                Ok(Box::new(HomeData {
                    items: page
                        .posts
                        .into_iter()
                        .map(|post| (account.clone(), post))
                        .collect(),
                    cursors: page
                        .next_cursor
                        .map(|c| (account.clone(), c))
                        .into_iter()
                        .collect(),
                    problems: Vec::new(),
                }))
            },
            move |r| Message::Home(r, more),
        )
    }

    /// The account the window acts as. A stored choice that is no longer among the accounts gives
    /// way to the first, so a removal can never leave the window with nothing to act as.
    fn active_account(&self) -> Option<&Account> {
        self.active
            .as_ref()
            .and_then(|id| self.accounts.iter().find(|a| &a.id == id))
            .or_else(|| self.accounts.first())
    }

    /// The page the window draws: the search results only while the field still holds the query
    /// that produced them, the timeline otherwise. This is the one place that decides, so the two
    /// can never disagree and a stale page cannot outlive the text that asked for it.
    fn shown_results(&self) -> Option<&SearchPage> {
        shown_page(&self.search, &self.results_for, self.results.as_ref())
    }

    /// Makes the stored choice agree with the accounts the keystore holds: a saved account that is
    /// gone gives way to the one already shown, and a first sign-in becomes the active account.
    fn settle_active(&mut self) {
        let chosen = self
            .prefs
            .active
            .as_ref()
            .and_then(|saved| self.accounts.iter().find(|a| &a.id.0 == saved))
            .map(|a| a.id.clone())
            .or_else(|| {
                self.active
                    .clone()
                    .filter(|id| self.accounts.iter().any(|a| &a.id == id))
            })
            .or_else(|| self.active_account().map(|a| a.id.clone()));
        self.active = chosen.clone();
        self.prefs.active = chosen.map(|id| id.0);
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SignedIn(Ok(accounts)) => {
                // The keystore answered, because an account was written to it.
                self.store.cleared();
                self.accounts = accounts;
                self.busy = false;
                self.adding = false;
                self.input.clear();
                self.settle_active();
                if self.accounts.is_empty() {
                    Task::none()
                } else {
                    self.fetch(false)
                }
            }
            Message::Ready(Ok(accounts)) => {
                // Reading the accounts is a keystore call, and it answered. A standing fault
                // clears when the fault is gone, not when everything else also goes right.
                self.store.cleared();
                self.accounts = accounts;
                self.busy = false;
                self.adding = false;
                self.input.clear();
                self.settle_active();
                if self.accounts.is_empty() {
                    Task::none()
                } else {
                    self.fetch(false)
                }
            }
            Message::Removed(Ok(accounts)) => {
                // The removal wrote to the keystore, so it answered.
                self.store.cleared();
                self.accounts = accounts;
                self.confirm_remove = None;
                self.drafts
                    .retain(|id, _| self.accounts.iter().any(|a| &a.id == id));
                self.thread = None;
                self.items.clear();
                self.cursors.clear();
                self.settle_active();
                if self.accounts.is_empty() {
                    self.draft.clear();
                    self.search.clear();
                    self.results = None;
                    self.results_for.clear();
                    Task::none()
                } else {
                    self.fetch(false)
                }
            }
            Message::Ready(Err(failure)) => {
                // Reading the accounts is a keystore call, so a failure here is the same standing
                // fault the sign-in path reports, and the panel has to offer the way out for it.
                if failure.store {
                    self.store.raised();
                } else {
                    self.problem.raise(ProblemKind::Accounts, failure.message);
                }
                Task::none()
            }
            Message::Removed(Err(e)) => {
                self.problem.raise(ProblemKind::Accounts, e);
                self.busy = false;
                Task::none()
            }
            Message::UseFileStore => {
                // The choice is written down only once the file can actually be used. Writing it
                // first would leave a person whose file is unreadable or unwritable with a
                // preference that sends every later start down the same broken path, and no way
                // back to the button that would let them try again after moving the file aside.
                match build_hub(true) {
                    Ok(hub) => {
                        self.prefs.file_store = true;
                        if let Err(e) = self.prefs.save() {
                            self.problem.raise(ProblemKind::SignIn, e);
                            return Task::none();
                        }
                        self.hub = Some(hub);
                        self.store.cleared();
                        self.problem.raise(
                            ProblemKind::SignIn,
                            "Sign-ins are kept in a file only you can read from now on. Try \
signing in again.",
                        );
                    }
                    Err(e) => self.problem.raise(ProblemKind::SignIn, e),
                }
                Task::none()
            }
            Message::SignedIn(Err(failure)) => {
                self.busy = false;
                if failure.store {
                    // The message line is left alone: the standing line above it says what
                    // happened and what to do, and passing news must not be able to bury it.
                    self.store.raised();
                } else {
                    self.problem.raise(ProblemKind::SignIn, failure.message);
                }
                Task::none()
            }
            Message::Pick(network) => {
                self.network = network;
                Task::none()
            }
            Message::Input(value) => {
                self.input = value;
                Task::none()
            }
            Message::AddAccount => {
                self.adding = true;
                Task::none()
            }
            Message::SignIn => {
                // The window draws Continue as unavailable while there is nothing to send and
                // while a sign-in is already waiting on the browser, so the key that submits the
                // field must do nothing in those two states as well. Otherwise Enter starts a
                // sign-in the button says it will not start, and a second one on top of the first.
                if self.busy || self.input.trim().is_empty() {
                    return Task::none();
                }
                let Some(hub) = self.hub.clone() else {
                    return Task::none();
                };
                self.busy = true;
                self.problem.clear(ProblemKind::SignIn);
                let network = self.network;
                let input = self.input.trim().to_owned();
                Task::perform(
                    async move {
                        let finished: Finished = match network {
                            Network::Bluesky => signin::bluesky(&input).await,
                            Network::Mastodon => signin::mastodon(&input).await,
                        }
                        .map_err(|e| SignInFailure::plain(e.spoken()))?;
                        hub.book()
                            .add(finished.account, finished.credentials)
                            .map_err(|e| SignInFailure::from_core(&e))?;
                        hub.book().list().map_err(|e| SignInFailure::from_core(&e))
                    },
                    Message::SignedIn,
                )
            }
            Message::Refresh => {
                // With no account there is nothing to fetch, and clearing the message first would
                // take away the only explanation on screen and put nothing in its place.
                if self.accounts.is_empty() {
                    self.problem.raise(
                        ProblemKind::Timeline,
                        "There is no account to refresh yet. Sign in first.",
                    );
                    return Task::none();
                }
                self.problem.clear(ProblemKind::Timeline);
                self.fetch(false)
            }
            Message::Older => {
                self.problem.clear(ProblemKind::Timeline);
                self.fetch(true)
            }
            Message::Home(Ok(data), more) => {
                if more {
                    self.items.extend(data.items);
                } else {
                    self.items = data.items;
                }
                self.cursors = data.cursors;
                self.problems = data.problems;
                self.problem.clear(ProblemKind::Timeline);
                Task::none()
            }
            Message::Home(Err(e), _) => {
                self.problem.raise(ProblemKind::Timeline, e);
                Task::none()
            }
            Message::Act(slot, action) => {
                let Some(hub) = self.hub.clone() else {
                    return Task::none();
                };
                let Some((account, post)) = self.post_at(slot) else {
                    return Task::none();
                };
                Task::perform(
                    async move {
                        hub.interact(&account, &post, action)
                            .await
                            .map(Box::new)
                            .map_err(|e| e.to_string())
                    },
                    move |r| Message::Acted(slot, r),
                )
            }
            Message::Acted(slot, Ok(post)) => {
                self.replace_post(slot, *post);
                self.problem.clear(ProblemKind::Action);
                Task::none()
            }
            Message::Acted(_, Err(e)) => {
                self.problem.raise(ProblemKind::Action, e);
                Task::none()
            }
            Message::OpenThread(index) => {
                let (Some(hub), Some((account, post))) =
                    (self.hub.clone(), self.items.get(index).cloned())
                else {
                    return Task::none();
                };
                self.problem.clear(ProblemKind::Thread);
                self.thread = Some(OpenThread {
                    account: account.clone(),
                    focus: post.clone(),
                    flat: vec![(
                        0,
                        ThreadNode::Post {
                            post: Box::new(post.clone()),
                        },
                    )],
                    loading: true,
                });
                Task::perform(
                    async move { hub.thread(&account, &post).await.map_err(|e| e.to_string()) },
                    |r| Message::Thread(r.map(Box::new)),
                )
            }
            Message::Thread(Ok(thread)) => {
                let flat = flatten_thread(&thread);
                let shown = self
                    .sent_reply
                    .as_ref()
                    .is_some_and(|sent| thread_shows(&flat, &sent.id));
                let settled = catch_up(self.sent_reply.as_ref(), shown);
                if let Some(open) = &mut self.thread {
                    open.flat = flat;
                    open.loading = false;
                }
                match settled {
                    CatchUp::Nothing => {
                        self.sent_reply = None;
                        self.problem.clear(ProblemKind::Thread);
                    }
                    // The server's own thread answer can arrive before it holds the reply, so the
                    // one re-ask is still owed and the window stays quiet until it has been made.
                    CatchUp::AskAgain => {}
                    CatchUp::SayIt => {
                        self.sent_reply = None;
                        self.problem
                            .raise(ProblemKind::Thread, REPLY_NOT_IN_THREAD.to_owned());
                    }
                }
                Task::none()
            }
            Message::CatchUp => {
                let Some(sent) = &mut self.sent_reply else {
                    return Task::none();
                };
                if sent.reasked {
                    return Task::none();
                }
                sent.reasked = true;
                self.reload_thread()
            }
            Message::Thread(Err(e)) => {
                if let Some(open) = &mut self.thread {
                    open.loading = false;
                }
                self.problem.raise(ProblemKind::Thread, e);
                Task::none()
            }
            Message::CloseThread => {
                self.thread = None;
                self.sent_reply = None;
                Task::none()
            }
            Message::SearchInput(value) => {
                self.search = value;
                Task::none()
            }
            Message::Search => {
                let (Some(hub), Some(account)) = (
                    self.hub.clone(),
                    self.active_account().map(|a| a.id.clone()),
                ) else {
                    return Task::none();
                };
                let query = self.search.trim().to_owned();
                if query.is_empty() {
                    return Task::none();
                }
                self.problem.clear(ProblemKind::Search);
                self.busy = true;
                Task::perform(
                    async move {
                        hub.search(&account, &query, None)
                            .await
                            .map(Box::new)
                            .map_err(|e| e.to_string())
                    },
                    Message::Searched,
                )
            }
            Message::Searched(result) => {
                self.busy = false;
                match result {
                    Ok(page) => {
                        self.results = Some(*page);
                        self.results_for = self.search.trim().to_owned();
                        self.problem.clear(ProblemKind::Search);
                    }
                    Err(e) => self.problem.raise(ProblemKind::Search, e),
                }
                Task::none()
            }
            Message::OpenProfile(profile) => {
                let (Some(hub), Some(account)) = (
                    self.hub.clone(),
                    self.active_account().map(|a| a.id.clone()),
                ) else {
                    return Task::none();
                };
                self.problem.clear(ProblemKind::Profile);
                let profile = *profile;
                let network = profile.network;
                let who = profile.remote_id.clone();
                self.profile = Some(OpenProfile {
                    account: account.clone(),
                    profile,
                    view: ProfileView::Posts,
                    posts: Vec::new(),
                    cursor: None,
                    loading: true,
                });
                Task::perform(
                    async move {
                        let fresh = hub
                            .profile(&account, network, &who)
                            .await
                            .map_err(|e| e.to_string())?;
                        let page = hub
                            .fetch(&account, &profile_feed(&who, ProfileView::Posts), None)
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(Box::new(LoadedProfile {
                            profile: fresh,
                            view: ProfileView::Posts,
                            posts: page.posts,
                            cursor: page.next_cursor,
                        }))
                    },
                    Message::ProfileLoaded,
                )
            }
            Message::ProfileLoaded(result) => {
                match result {
                    Ok(loaded) => {
                        if let Some(open) = &mut self.profile {
                            // The person's details are the same on every tab, so they are
                            // always worth keeping. The posts are not: they belong to the tab
                            // that asked, and a slower answer for a tab that has since been
                            // left would put its posts under the wrong name.
                            open.profile = loaded.profile;
                            if open.view == loaded.view {
                                open.posts = loaded.posts;
                                open.cursor = loaded.cursor;
                                open.loading = false;
                            }
                        }
                        self.problem.clear(ProblemKind::Profile);
                    }
                    Err(e) => {
                        if let Some(open) = &mut self.profile {
                            open.loading = false;
                        }
                        self.problem.raise(ProblemKind::Profile, e);
                    }
                }
                Task::none()
            }
            Message::MoreProfile => {
                let (Some(hub), Some(open)) = (self.hub.clone(), self.profile.clone()) else {
                    return Task::none();
                };
                let Some(cursor) = open.cursor.clone() else {
                    return Task::none();
                };
                let account = open.account;
                let who = open.profile.remote_id;
                let view = open.view;
                self.problem.clear(ProblemKind::Profile);
                Task::perform(
                    async move {
                        hub.fetch(&account, &profile_feed(&who, view), Some(&cursor))
                            .await
                            .map(Box::new)
                            .map_err(|e| e.to_string())
                    },
                    Message::MoreProfileLoaded,
                )
            }
            Message::MoreProfileLoaded(result) => {
                match result {
                    Ok(page) => {
                        if let Some(open) = &mut self.profile {
                            open.posts.extend(page.posts);
                            open.cursor = page.next_cursor;
                        }
                        self.problem.clear(ProblemKind::Profile);
                    }
                    Err(e) => self.problem.raise(ProblemKind::Profile, e),
                }
                Task::none()
            }
            Message::ProfileTab(view) => {
                let (Some(hub), Some(open)) = (self.hub.clone(), self.profile.clone()) else {
                    return Task::none();
                };
                let Some(view) = tab_press(open.view, view) else {
                    return Task::none();
                };
                let account = open.account;
                let person = open.profile;
                let who = person.remote_id.clone();
                if let Some(live) = &mut self.profile {
                    live.view = view;
                    // The list on screen was drawn for the tab that asked for it, so pressing
                    // another tab empties it instead of showing one tab's posts under another
                    // tab's name while the request is out.
                    live.posts.clear();
                    live.cursor = None;
                    live.loading = true;
                }
                self.problem.clear(ProblemKind::Profile);
                Task::perform(
                    async move {
                        let page = hub
                            .fetch(&account, &profile_feed(&who, view), None)
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(Box::new(LoadedProfile {
                            profile: person,
                            view,
                            posts: page.posts,
                            cursor: page.next_cursor,
                        }))
                    },
                    Message::ProfileLoaded,
                )
            }
            Message::Relate(action) => {
                let (Some(hub), Some(open)) = (self.hub.clone(), self.profile.clone()) else {
                    return Task::none();
                };
                self.problem.clear(ProblemKind::Profile);
                let account = open.account;
                let target = open.profile;
                Task::perform(
                    async move {
                        hub.relate(&account, &target, action)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::Related,
                )
            }
            Message::Related(result) => {
                match result {
                    Ok(viewer) => {
                        // The follower count on screen is the server's answer from before this
                        // press, and the press has just changed it: following someone turns
                        // "0 followers" into a number the window knows is out of date. Asking
                        // again is the only honest way to show a count rather than a stale one.
                        let (Some(hub), Some(open)) = (self.hub.clone(), self.profile.clone())
                        else {
                            return Task::none();
                        };
                        let account = open.account;
                        let network = open.profile.network;
                        let who = open.profile.remote_id;
                        let view = open.view;
                        // The account answer the refetch below brings back carries no
                        // relationship, so on its own it would put the button back to what it
                        // said before the press. The press's own answer is the newer one.
                        let known = viewer;
                        if let Some(live) = &mut self.profile {
                            live.profile.viewer = known;
                            live.loading = true;
                        }
                        self.problem.clear(ProblemKind::Profile);
                        return Task::perform(
                            async move {
                                let mut fresh = hub
                                    .profile(&account, network, &who)
                                    .await
                                    .map_err(|e| e.to_string())?;
                                fresh.viewer = known;
                                let page = hub
                                    .fetch(&account, &profile_feed(&who, ProfileView::Posts), None)
                                    .await
                                    .map_err(|e| e.to_string())?;
                                Ok(Box::new(LoadedProfile {
                                    profile: fresh,
                                    view,
                                    posts: page.posts,
                                    cursor: page.next_cursor,
                                }))
                            },
                            Message::ProfileLoaded,
                        );
                    }
                    Err(e) => self.problem.raise(ProblemKind::Profile, e),
                }
                Task::none()
            }
            Message::CloseProfile => {
                self.profile = None;
                Task::none()
            }
            Message::ToggleErrorDetails => {
                self.problem.toggle();
                Task::none()
            }
            Message::Draft(value) => {
                self.draft = value;
                Task::none()
            }
            Message::Publish => {
                let (Some(hub), Some(account)) = (
                    self.hub.clone(),
                    self.active_account().map(|a| a.id.clone()),
                ) else {
                    return Task::none();
                };
                if self.posting {
                    return Task::none();
                }
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                let Some(out) = post_outgoing(&self.draft, stamp) else {
                    return Task::none();
                };
                self.posting = true;
                self.problem.clear(ProblemKind::Publish);
                Task::perform(
                    async move { hub.publish(&account, &out).await.map_err(|e| e.to_string()) },
                    Message::Published,
                )
            }
            Message::Published(Ok(_)) => {
                self.posting = false;
                self.draft.clear();
                self.problem.clear(ProblemKind::Publish);
                self.fetch(false)
            }
            Message::Published(Err(e)) => {
                self.posting = false;
                self.problem.raise(ProblemKind::Publish, e);
                Task::none()
            }
            Message::LikedBy(slot) => {
                let (Some(hub), Some((account, post))) = (self.hub.clone(), self.post_at(slot))
                else {
                    return Task::none();
                };
                self.problem.clear(ProblemKind::LikedBy);
                self.liked_by_post = Some((account.clone(), post.clone()));
                self.liked_by = Some(OpenLikedBy {
                    heading: liked_heading(&post),
                    people: Vec::new(),
                    cursor: None,
                    loading: true,
                });
                Task::perform(
                    async move {
                        let (people, cursor) = hub
                            .liked_by(&account, &post, None)
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(Box::new(PeoplePage { people, cursor }))
                    },
                    Message::LikedByLoaded,
                )
            }
            Message::LikedByLoaded(result) => {
                match result {
                    Ok(page) => {
                        if let Some(open) = &mut self.liked_by {
                            open.people = page.people;
                            open.cursor = page.cursor;
                            open.loading = false;
                        }
                        self.problem.clear(ProblemKind::LikedBy);
                    }
                    Err(e) => {
                        if let Some(open) = &mut self.liked_by {
                            open.loading = false;
                        }
                        self.problem.raise(ProblemKind::LikedBy, e);
                    }
                }
                Task::none()
            }
            Message::MoreLikedBy => {
                let (Some(hub), Some(open), Some((account, post))) = (
                    self.hub.clone(),
                    self.liked_by.clone(),
                    self.liked_by_post.clone(),
                ) else {
                    return Task::none();
                };
                let Some(cursor) = open.cursor.clone() else {
                    return Task::none();
                };
                self.problem.clear(ProblemKind::LikedBy);
                Task::perform(
                    async move {
                        let (people, cursor) = hub
                            .liked_by(&account, &post, Some(&cursor))
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(Box::new(PeoplePage { people, cursor }))
                    },
                    Message::MoreLikedByLoaded,
                )
            }
            Message::MoreLikedByLoaded(result) => {
                match result {
                    Ok(page) => {
                        if let Some(open) = &mut self.liked_by {
                            open.people.extend(page.people);
                            open.cursor = page.cursor;
                        }
                        self.problem.clear(ProblemKind::LikedBy);
                    }
                    Err(e) => self.problem.raise(ProblemKind::LikedBy, e),
                }
                Task::none()
            }
            Message::CloseLikedBy => {
                self.liked_by = None;
                self.liked_by_post = None;
                Task::none()
            }
            Message::Notifications => {
                let (Some(hub), Some(account)) = (
                    self.hub.clone(),
                    self.active_account().map(|a| a.id.clone()),
                ) else {
                    return Task::none();
                };
                self.problem.clear(ProblemKind::Notifications);
                self.notifications = Some(OpenNotifications {
                    items: Vec::new(),
                    cursor: None,
                    loading: true,
                });
                Task::perform(
                    async move {
                        let (items, cursor) = hub
                            .notifications(&account, None)
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(Box::new(NotificationsPage { items, cursor }))
                    },
                    Message::NotificationsLoaded,
                )
            }
            Message::NotificationsLoaded(result) => {
                match result {
                    Ok(page) => {
                        if let Some(open) = &mut self.notifications {
                            open.items = page.items;
                            open.cursor = page.cursor;
                            open.loading = false;
                        }
                        self.problem.clear(ProblemKind::Notifications);
                    }
                    Err(e) => {
                        if let Some(open) = &mut self.notifications {
                            open.loading = false;
                        }
                        self.problem.raise(ProblemKind::Notifications, e);
                    }
                }
                Task::none()
            }
            Message::MoreNotifications => {
                let (Some(hub), Some(open)) = (self.hub.clone(), self.notifications.clone()) else {
                    return Task::none();
                };
                let Some(cursor) = open.cursor.clone() else {
                    return Task::none();
                };
                let Some(account) = self.active_account().map(|a| a.id.clone()) else {
                    return Task::none();
                };
                self.problem.clear(ProblemKind::Notifications);
                Task::perform(
                    async move {
                        let (items, cursor) = hub
                            .notifications(&account, Some(&cursor))
                            .await
                            .map_err(|e| e.to_string())?;
                        Ok(Box::new(NotificationsPage { items, cursor }))
                    },
                    Message::MoreNotificationsLoaded,
                )
            }
            Message::MoreNotificationsLoaded(result) => {
                match result {
                    Ok(page) => {
                        if let Some(open) = &mut self.notifications {
                            open.items.extend(page.items);
                            open.cursor = page.cursor;
                        }
                        self.problem.clear(ProblemKind::Notifications);
                    }
                    Err(e) => self.problem.raise(ProblemKind::Notifications, e),
                }
                Task::none()
            }
            Message::CloseNotifications => {
                self.notifications = None;
                Task::none()
            }
            Message::StartReply(slot) => {
                let Some((account, post)) = self.post_at(slot) else {
                    return Task::none();
                };
                self.reply = Some(ReplyDraft {
                    account,
                    post,
                    text: String::new(),
                    sending: false,
                });
                self.problem.clear(ProblemKind::Publish);
                Task::none()
            }
            Message::ReplyText(value) => {
                if let Some(reply) = &mut self.reply {
                    reply.text = value;
                }
                Task::none()
            }
            Message::CancelReply => {
                self.reply = None;
                Task::none()
            }
            Message::SendReply => {
                let (Some(hub), Some(reply)) = (self.hub.clone(), self.reply.clone()) else {
                    return Task::none();
                };
                if reply.sending {
                    return Task::none();
                }
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                let Some(out) = reply_outgoing(&reply, stamp) else {
                    return Task::none();
                };
                if let Some(live) = &mut self.reply {
                    live.sending = true;
                }
                self.problem.clear(ProblemKind::Publish);
                Task::perform(
                    async move {
                        hub.publish(&reply.account, &out)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    Message::Replied,
                )
            }
            Message::Replied(Ok(id)) => {
                let Some(hub) = self.hub.clone() else {
                    return Task::none();
                };
                let Some(reply) = self.reply.take() else {
                    return Task::none();
                };
                self.problem.clear(ProblemKind::Publish);
                let account = reply.account;
                let answered = reply.post;
                self.sent_reply = Some(SentReply {
                    id: RemoteId(id),
                    reasked: false,
                });
                // A reply is a descendant of the post it answers, and only of that post. Standing
                // in a thread about some other post and sending a reply to one of its ancestors
                // would put the answer in a conversation the window is not showing, which reads as
                // a reply that went nowhere. So the window shows the conversation it answered.
                self.thread = Some(OpenThread {
                    account: account.clone(),
                    focus: answered.clone(),
                    flat: Vec::new(),
                    loading: true,
                });
                Task::perform(
                    async move {
                        hub.thread(&account, &answered)
                            .await
                            .map(Box::new)
                            .map_err(|e| e.to_string())
                    },
                    Message::Thread,
                )
            }
            Message::Replied(Err(e)) => {
                if let Some(live) = &mut self.reply {
                    live.sending = false;
                }
                self.problem.raise(ProblemKind::Publish, e);
                Task::none()
            }
            Message::Theme(key) => {
                self.prefs.theme = key;
                self.restyle()
            }
            Message::Accent(hex) => {
                self.prefs.accent = hex;
                self.restyle()
            }
            Message::Shape(key) => {
                self.prefs.shape = key;
                self.restyle()
            }
            Message::ClearTheme => {
                self.notice = Some("Back to the preset".to_owned());
                self.prefs.custom.clear();
                self.restyle()
            }
            Message::Font(key) => {
                self.prefs.font = key;
                self.restyle()
            }
            Message::ThemePath(path) => {
                self.theme_path = path;
                Task::none()
            }
            Message::ExportTheme => {
                self.notice = None;
                let path = self.theme_path.clone();
                let written = self
                    .theme
                    .to_json()
                    .map_err(|e| e.to_string())
                    .and_then(|json| {
                        std::fs::write(&path, json)
                            .map_err(|e| format!("Could not write {path}: {e}"))
                    });
                match written {
                    Ok(()) => {
                        self.notice = Some(format!("Theme written to {path}"));
                        self.problem.clear(ProblemKind::Settings);
                    }
                    Err(e) => self.problem.raise(ProblemKind::Settings, e),
                }
                Task::none()
            }
            Message::ImportTheme => {
                self.notice = None;
                let path = self.theme_path.clone();
                match std::fs::read_to_string(&path) {
                    Ok(text) => match Theme::from_json(&text) {
                        Ok(theme) => {
                            self.prefs.custom = text;
                            self.theme = theme;
                            self.notice = Some(format!("Using the theme in {path}"));
                            match self.prefs.save() {
                                Ok(()) => self.problem.clear(ProblemKind::Settings),
                                Err(e) => self.problem.raise(ProblemKind::Settings, e),
                            }
                        }
                        Err(e) => {
                            self.problem.raise(
                                ProblemKind::Settings,
                                format!("That file is not a theme: {e}"),
                            );
                        }
                    },
                    Err(e) => self
                        .problem
                        .raise(ProblemKind::Settings, format!("Could not read {path}: {e}")),
                }
                Task::none()
            }
            Message::Activate(id) => {
                // Everything the old account asked for belongs to the old account: its page, its
                // timeline, its open thread and profile, and a draft that was never posted. The
                // draft waits for the account it was written for, so switching back returns it and
                // switching away can never post it as someone else.
                if self.active_account().map(|a| a.id.clone()) == Some(id.clone()) {
                    return Task::none();
                }
                if !self.accounts.iter().any(|a| a.id == id) {
                    return Task::none();
                }
                if let Some(current) = self.active_account().map(|a| a.id.clone()) {
                    if self.draft.trim().is_empty() {
                        self.drafts.remove(&current);
                    } else {
                        self.drafts.insert(current, self.draft.clone());
                    }
                }
                self.draft = self.drafts.remove(&id).unwrap_or_default();
                self.active = Some(id.clone());
                self.search.clear();
                self.results = None;
                self.results_for.clear();
                self.items.clear();
                self.cursors.clear();
                self.thread = None;
                self.profile = None;
                self.confirm_remove = None;
                self.prefs.active = Some(id.0.clone());
                if let Err(e) = self.prefs.save() {
                    self.problem.raise(ProblemKind::Settings, e);
                }
                self.fetch(false)
            }
            Message::AskRemove(id) => {
                self.confirm_remove = Some(id);
                Task::none()
            }
            Message::KeepAccount => {
                self.confirm_remove = None;
                Task::none()
            }
            Message::Remove(id) => {
                let Some(hub) = self.hub.clone() else {
                    return Task::none();
                };
                Task::perform(
                    async move {
                        hub.book().remove(&id).map_err(|e| e.to_string())?;
                        hub.book().list().map_err(|e| e.to_string())
                    },
                    Message::Removed,
                )
            }
        }
    }

    /// The typeface the window draws in: the bundled Paper Mono, or the platform's own.
    fn typeface(&self) -> iced::Font {
        let mono = if self.prefs.custom.is_empty() {
            self.prefs.font != "system"
        } else {
            matches!(self.theme.font, FontChoice::PaperMono)
        };
        if mono {
            iced::Font::with_name("Paper Mono")
        } else {
            iced::Font {
                family: iced::font::Family::SansSerif,
                ..iced::Font::DEFAULT
            }
        }
    }

    /// A run of text in the theme's typeface.
    /// Post text with mentions, hashtags and links drawn in the colours the design system gives
    /// them, so the desktop shows the same three distinctions the web does.
    fn post_spans<'a>(&self, text: &'a RichText) -> Vec<Span<'a>> {
        post_spans(
            text,
            color(self.theme.colors.ink),
            color(self.theme.colors.mention),
            color(self.theme.colors.accent),
        )
    }

    fn words<'a>(&self, body: impl iced::widget::text::IntoFragment<'a>) -> iced::widget::Text<'a> {
        text(body)
            .font(self.typeface())
            .line_height(iced::widget::text::LineHeight::Relative(
                self.theme.line_height,
            ))
    }

    /// A text size from the theme's scale, so an imported file can make the whole app larger.
    fn scaled(&self, base: u16) -> f32 {
        let scaled = f32::from(base) * self.theme.font_scale;
        scaled.round().clamp(8.0, 48.0)
    }

    /// A gap or a padding from the theme's density, so a compact theme fits more on screen.
    fn spaced(&self, base: u16) -> f32 {
        let factor = match self.theme.density {
            Density::Compact => 0.7,
            Density::Comfortable => 1.0,
        };
        f32::from(base) * factor
    }

    /// Applies the saved look to the window, then writes it back for the next run.
    fn restyle(&mut self) -> Task<Message> {
        self.theme = theme_for(&self.prefs);
        match self.prefs.save() {
            Ok(()) => self.problem.clear(ProblemKind::Settings),
            Err(e) => self.problem.raise(ProblemKind::Settings, e),
        }
        Task::none()
    }

    /// One tick while a reply has gone out and the thread has not been asked a second time for it.
    /// The subscription goes away as soon as the re-ask is made or the reply is seen, so the window
    /// asks once and never polls.
    pub fn subscription(&self) -> Subscription<Message> {
        match &self.sent_reply {
            Some(sent) if !sent.reasked => {
                iced::time::every(std::time::Duration::from_secs(1)).map(|_| Message::CatchUp)
            }
            _ => Subscription::none(),
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let dim = color(self.theme.colors.ink2);
        let mut page = Column::new()
            .spacing(self.spaced(8))
            .padding(self.spaced(16))
            .max_width(640);
        page = page.push(
            row![
                self.words("Kokofeed").size(self.scaled(18)),
                container(self.words("")).width(Length::Fill),
                button("notifications").on_press(Message::Notifications),
                button("Refresh").on_press(Message::Refresh),
                button("+ account").on_press(Message::AddAccount),
            ]
            .spacing(self.spaced(8)),
        );
        page = page.push(self.display_view(dim));
        page = page.push(self.theme_file_view());
        // The reply box sits directly above the list, next to the post it answers, rather than up
        // among the look's controls.
        if let Some(reply) = &self.reply {
            page = page.push(self.reply_box(reply, dim));
        }
        // The standing line carries the fault and nothing else: the fact that the keystore did
        // not answer is what a person has to weigh. The offer and its single button live in the
        // sign-in panel, where the person is stuck.
        if self.store.words().is_some() || self.hub.is_none() {
            if let Some(sentence) = self.store.words() {
                page = page.push(
                    self.words(sentence.to_owned())
                        .color(color(self.theme.colors.danger)),
                );
            }
        }
        if let Some(problem) = self.problem.words() {
            let (sentence, detail) = split_problem(problem);
            page = page.push(
                self.words(sentence.to_owned())
                    .color(color(self.theme.colors.danger)),
            );
            if let Some(detail) = detail {
                page = page.push(
                    button(
                        self.words(if self.problem.is_open() {
                            "hide details"
                        } else {
                            "details"
                        })
                        .size(self.scaled(11)),
                    )
                    .style(button::text)
                    .on_press(Message::ToggleErrorDetails),
                );
                if self.problem.is_open() {
                    page = page.push(
                        self.words(detail.to_owned())
                            .size(self.scaled(11))
                            .color(dim),
                    );
                }
            }
        }
        if self.accounts.is_empty() || self.adding {
            page = page.push(self.sign_in_view(dim));
        } else if self.liked_by.is_some() {
            page = page.push(self.liked_by_view(dim));
        } else if self.notifications.is_some() {
            page = page.push(self.notifications_view(dim));
        } else if self.profile.is_some() {
            page = page.push(self.profile_view(dim));
        } else if self.thread.is_some() {
            page = page.push(self.thread_view(dim));
        } else {
            page = page.push(self.timeline_view(dim));
        }
        container(scrollable(page)).center_x(Length::Fill).into()
    }

    fn theme_file_view(&self) -> Element<'_, Message> {
        let dim = color(self.theme.colors.ink2);
        let mut line = row![
            container(
                self.words("Theme file")
                    .size(self.scaled(11))
                    .color(dim)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .width(Length::Fixed(self.spaced(104))),
            container(
                text_input("path to a .kokotheme.json", &self.theme_path)
                    .on_input(Message::ThemePath)
                    .size(self.scaled(12))
            )
            .width(Length::Fill),
            button(self.words("Export").size(self.scaled(11))).on_press(Message::ExportTheme),
            button(self.words("Import").size(self.scaled(11))).on_press(Message::ImportTheme),
        ]
        .spacing(self.spaced(6))
        .align_y(iced::Alignment::Center);
        if !self.prefs.custom.is_empty() {
            line = line.push(
                button(self.words("Clear").size(self.scaled(11))).on_press(Message::ClearTheme),
            );
        }
        let mut block = Column::new().spacing(self.spaced(2)).push(line);
        if let Some(note) = &self.notice {
            block = block.push(
                self.words(note.clone())
                    .size(self.scaled(11))
                    .color(color(self.theme.colors.ok)),
            );
        }
        block.into()
    }

    fn display_view(&self, dim: iced::Color) -> Element<'_, Message> {
        let mut presets = row![].spacing(self.spaced(2));
        for preset in Preset::ALL {
            let chosen = self.prefs.theme == preset.key();
            let style = if chosen {
                button::primary
            } else {
                button::text
            };
            presets = presets.push(
                button(self.words(preset.key()).size(self.scaled(11)))
                    .style(style)
                    .on_press(Message::Theme(preset.key().to_owned())),
            );
        }
        let mut shapes = row![].spacing(self.spaced(2));
        for shape in ["sharp", "rounded", "pill"] {
            let chosen = self.prefs.shape == shape;
            let style = if chosen {
                button::primary
            } else {
                button::text
            };
            shapes = shapes.push(
                button(self.words(shape).size(self.scaled(11)))
                    .style(style)
                    .on_press(Message::Shape(shape.to_owned())),
            );
        }
        let mut fonts = row![].spacing(self.spaced(2));
        for key in ["mono", "system"] {
            let chosen = self.prefs.font == key;
            let style = if chosen {
                button::primary
            } else {
                button::text
            };
            fonts = fonts.push(
                button(self.words(key).size(self.scaled(11)))
                    .style(style)
                    .on_press(Message::Font(key.to_owned())),
            );
        }
        let mut accents = row![].spacing(self.spaced(2));
        let plain = self.prefs.accent.is_none();
        let style = if plain { button::primary } else { button::text };
        accents = accents.push(
            button(self.words("theme").size(self.scaled(11)))
                .style(style)
                .on_press(Message::Accent(None)),
        );
        for (_, swatch) in kokofeed_design::accent_presets().unwrap_or_default() {
            let hex = swatch.to_hex();
            let chosen = self.prefs.accent.as_deref() == Some(hex.as_str());
            let style = if chosen {
                button::primary
            } else {
                button::text
            };
            accents = accents.push(
                button(
                    self.words("\u{25a0}")
                        .size(self.scaled(17))
                        .color(color(swatch)),
                )
                .style(style)
                .on_press(Message::Accent(Some(hex))),
            );
        }
        let label = |body: &'static str| {
            container(self.words(body).size(self.scaled(11)).color(dim))
                .width(Length::Fixed(self.spaced(72)))
        };
        column![
            row![label("Theme"), presets].spacing(self.spaced(6)),
            row![label("Accent"), accents].spacing(self.spaced(6)),
            row![label("Corners"), shapes].spacing(self.spaced(6)),
            row![label("Type"), fonts].spacing(self.spaced(6)),
        ]
        .spacing(self.spaced(4))
        .into()
    }

    fn sign_in_view(&self, dim: iced::Color) -> Element<'_, Message> {
        let tab = |label: &'static str, network: Network| {
            let b = button(label);
            if self.network == network {
                b.style(button::primary)
            } else {
                b.style(button::secondary)
            }
            .on_press(Message::Pick(network))
        };
        // The promise under the field has to match what the window knows. When the keystore has
        // already failed, promising that keys live there is false in the one moment it matters, so
        // the sentence becomes the way out instead.
        let keys_words = if self.prefs.file_store {
            let where_it_goes = crate::prefs::file_store_path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "your config folder".to_owned());
            format!(
                "You approve access on your own server in the browser. Kokofeed never sees your password, and keeps your sign-ins in one file at {where_it_goes}, which only you can read. The key sits in that file in plain text, so anyone who can read that file can read the key. On Windows that file relies on the account's own folder permissions."
            )
        } else if self.store.words().is_some() || self.hub.is_none() {
            let where_it_goes = crate::prefs::file_store_path()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "your config folder".to_owned());
            format!(
                "Kokofeed cannot reach the system keystore on this machine, so a sign-in cannot be saved there. It can keep sign-ins in one file at {where_it_goes}, which only you can read. The key sits in that file in plain text, so anyone who can read that file can read the key. On Windows that file relies on the account's own folder permissions."
            )
        } else {
            "You approve access on your own server in the browser. Kokofeed never sees your password, and keeps its keys in the system keystore."
                .to_owned()
        };
        let hint = match self.network {
            Network::Bluesky => "alice.bsky.social",
            Network::Mastodon => "mastodon.social",
        };
        // The whole sign-in is one task: the browser step, then the token exchange, then saving
        // the sign-in in the system keystore. Naming only the browser sent people to the wrong
        // place while the window was waiting on the keystore, which took two minutes once.
        let mut go = button(if self.busy {
            "Signing in. Finish in your browser if it is open."
        } else {
            "Continue"
        });
        if !self.busy && !self.input.trim().is_empty() {
            go = go.on_press(Message::SignIn);
        }
        column![
            self.words("Sign in").size(self.scaled(22)),
            row![
                tab("Bluesky", Network::Bluesky),
                tab("Mastodon", Network::Mastodon)
            ]
            .spacing(self.spaced(8)),
            text_input(hint, &self.input)
                .on_input(Message::Input)
                .on_submit(Message::SignIn),
            go,
            self.words(keys_words).size(self.scaled(12)).color(dim),
            if self.store.words().is_some() || self.hub.is_none() {
                if self.prefs.file_store {
                    button(
                        self.words("Keeping sign-ins in that file")
                            .size(self.scaled(11)),
                    )
                    .style(button::text)
                } else {
                    button(
                        self.words("Keep it in a file instead")
                            .size(self.scaled(11)),
                    )
                    .style(button::text)
                    .on_press(Message::UseFileStore)
                }
            } else {
                button(self.words("").size(self.scaled(11))).style(button::text)
            },
        ]
        .spacing(self.spaced(10))
        .into()
    }

    fn timeline_view(&self, dim: iced::Color) -> Element<'_, Message> {
        let mut list = Column::new().spacing(self.spaced(0));
        let mut chips = row![].spacing(self.spaced(8));
        let active_id = self.active_account().map(|a| a.id.clone());
        for a in &self.accounts {
            let chosen = active_id.as_ref() == Some(&a.id);
            // The label is the switch and nothing else. Removal has its own control beside it,
            // because a chip that deletes on a press aimed at using it is a trap.
            let label = button(self.words(format!("@{}", a.handle)).size(self.scaled(12)))
                .style(if chosen {
                    button::primary
                } else {
                    button::text
                })
                .on_press(Message::Activate(a.id.clone()));
            chips = chips.push(label);
            chips = chips.push(
                button(self.words("x").size(self.scaled(11)))
                    .style(button::text)
                    .on_press(Message::AskRemove(a.id.clone())),
            );
        }
        list = list.push(chips);
        if let Some(asked) = &self.confirm_remove {
            if let Some(a) = self.accounts.iter().find(|a| &a.id == asked) {
                list = list.push(
                    row![
                        self.words(format!("Remove @{} from this window?", a.handle))
                            .size(self.scaled(12)),
                        button(self.words("Remove").size(self.scaled(12)))
                            .style(button::danger)
                            .on_press(Message::Remove(a.id.clone())),
                        button(self.words("Keep").size(self.scaled(12)))
                            .style(button::text)
                            .on_press(Message::KeepAccount),
                    ]
                    .spacing(self.spaced(8)),
                );
            }
        }
        let mut find = button(if self.busy { "Searching..." } else { "Search" });
        if !self.busy && !self.search.trim().is_empty() {
            find = find.on_press(Message::Search);
        }
        list = list.push(
            row![
                text_input("Search people and posts", &self.search)
                    .on_input(Message::SearchInput)
                    .on_submit(Message::Search),
                find,
            ]
            .spacing(self.spaced(6)),
        );
        let mut send = button(if self.posting { "Posting..." } else { "Post" });
        if !self.posting && !self.draft.trim().is_empty() {
            send = send.on_press(Message::Publish);
        }
        let posting_as = self
            .active_account()
            .map_or(String::new(), |a| format!("Posting as @{}", a.handle));
        list = list.push(
            column![
                text_input("What's happening?", &self.draft)
                    .on_input(Message::Draft)
                    .on_submit(Message::Publish),
                row![
                    self.words(posting_as).size(self.scaled(11)).color(dim),
                    container(self.words("")).width(Length::Fill),
                    send
                ],
            ]
            .spacing(self.spaced(6)),
        );
        for p in &self.problems {
            list = list.push(
                self.words(p.clone())
                    .size(self.scaled(12))
                    .color(color(self.theme.colors.danger)),
            );
        }
        if let Some(results) = self.shown_results() {
            if !results.people.is_empty() {
                list = list.push(self.words("People").size(self.scaled(12)).color(dim));
            }
            for person in &results.people {
                let name = person
                    .display_name
                    .clone()
                    .unwrap_or_else(|| person.handle.clone());
                list = list.push(
                    row![
                        self.words(name).size(self.scaled(13)),
                        self.words(format!("@{}", person.handle))
                            .size(self.scaled(12))
                            .color(dim),
                        container(self.words("")).width(Length::Fill),
                        button(self.words("open").size(self.scaled(12)))
                            .style(button::text)
                            .on_press(Message::OpenProfile(Box::new(person.clone()))),
                    ]
                    .spacing(self.spaced(8))
                    .align_y(iced::Alignment::Center),
                );
            }
            if !results.posts.is_empty() {
                list = list.push(self.words("Posts").size(self.scaled(12)).color(dim));
            }
            for (index, post) in results.posts.iter().enumerate() {
                list = list.push(self.post_view(Slot::Search(index), post, dim));
            }
            if !results.hashtags.is_empty() {
                list = list.push(self.words("Hashtags").size(self.scaled(12)).color(dim));
            }
            for tag in &results.hashtags {
                // Drawn rather than dropped: the server found this tag for the query, and a window
                // that answers "nothing found" over it is claiming to know more than it does. The
                // row carries no press because there is no tag feed to open yet.
                list = list.push(
                    row![self
                        .words(format!("#{tag}"))
                        .size(self.scaled(13))
                        .color(dim)]
                    .spacing(self.spaced(8)),
                );
            }
            if nothing_found(results) {
                list = list.push(self.words("Nothing found for that.").color(dim));
            }
        } else {
            for (index, (_, post)) in self.items.iter().enumerate() {
                list = list.push(self.post_view(Slot::Home(index), post, dim));
            }
            // A timeline that failed to load is not an empty timeline. The line above already
            // says what happened, and a per-account failure is a reason too.
            if self.items.is_empty()
                && self.problems.is_empty()
                && !self.problem.about(ProblemKind::Timeline)
            {
                list = list.push(self.words("Nothing here yet.").color(dim));
            }
            if !self.cursors.is_empty() {
                list = list.push(button("Older posts").on_press(Message::Older));
            }
        }
        list.into()
    }

    /// A person's profile: who they are, how the signed-in account relates to them, and their posts.
    fn profile_view(&self, dim: iced::Color) -> Element<'_, Message> {
        let Some(open) = &self.profile else {
            return self.timeline_view(dim);
        };
        let person = &open.profile;
        let name = person
            .display_name
            .clone()
            .unwrap_or_else(|| person.handle.clone());
        let mut list = Column::new().spacing(self.spaced(6));
        let status = if open.loading {
            "Loading...".to_owned()
        } else {
            format!("@{}", person.handle)
        };
        list = list.push(
            row![
                button(self.words("Back").size(self.scaled(12))).on_press(Message::CloseProfile),
                self.words(status).size(self.scaled(11)).color(dim),
            ]
            .spacing(self.spaced(8))
            .align_y(iced::Alignment::Center),
        );
        list = list.push(self.words(name).size(self.scaled(18)));
        if let Some(bio) = &person.bio {
            list = list.push(rich_text(self.post_spans(bio)).size(self.scaled(13)));
        }
        let followers = person
            .followers
            .map_or(String::new(), |n| format!("{n} followers"));
        let following = person
            .following
            .map_or(String::new(), |n| format!("{n} following"));
        let counts = [followers, following]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<String>>()
            .join(", ");
        if !counts.is_empty() {
            list = list.push(self.words(counts).size(self.scaled(11)).color(dim));
        }
        let (label, action) = follow_choice(&person.viewer);
        let mut follow = button(self.words(label).size(self.scaled(12)));
        follow = if person.viewer.following {
            follow.style(button::primary)
        } else {
            follow.style(button::text)
        };
        let (mute_label, mute_action, muted) = mute_choice(&person.viewer);
        let (block_label, block_action, blocked) = block_choice(&person.viewer);
        let mute = button(self.words(mute_label).size(self.scaled(12)))
            .style(if muted { button::primary } else { button::text })
            .on_press(Message::Relate(mute_action));
        let block = button(self.words(block_label).size(self.scaled(12)))
            .style(if blocked {
                button::primary
            } else {
                button::text
            })
            .on_press(Message::Relate(block_action));
        list = list.push(
            row![
                container(self.words("")).width(Length::Fill),
                follow.on_press(Message::Relate(action)),
                mute,
                block,
            ]
            .spacing(self.spaced(8)),
        );
        if let Some(note) = pending_note(&person.viewer) {
            list = list.push(self.words(note).size(self.scaled(11)).color(dim));
        }
        if let Some(note) = block_note(&person.viewer) {
            list = list.push(self.words(note).size(self.scaled(11)).color(dim));
        }
        let mut tabs = row![]
            .spacing(self.spaced(6))
            .align_y(iced::Alignment::Center);
        for view in PROFILE_TABS {
            let tab = if view == open.view {
                button(self.words(tab_label(view)).size(self.scaled(12))).style(button::primary)
            } else {
                button(self.words(tab_label(view)).size(self.scaled(12))).style(button::text)
            };
            tabs = tabs.push(tab.on_press(Message::ProfileTab(view)));
        }
        list = list.push(tabs);
        for (index, post) in open.posts.iter().enumerate() {
            list = list.push(self.post_view(Slot::Profile(index), post, dim));
        }
        // Same rule as the timeline: a profile that did not load has no claim to being empty.
        if open.posts.is_empty() && !open.loading && !self.problem.about(ProblemKind::Profile) {
            list = list.push(self.words(empty_tab(open.view)).color(dim));
        }
        if open.cursor.is_some() {
            list = list.push(button("Older posts").on_press(Message::MoreProfile));
        }
        list.into()
    }

    /// The people who liked one post, named as the network names them.
    fn liked_by_view(&self, dim: iced::Color) -> Element<'_, Message> {
        let Some(open) = &self.liked_by else {
            return self.timeline_view(dim);
        };
        let mut list = Column::new().spacing(self.spaced(6));
        let status = if open.loading {
            "Loading...".to_owned()
        } else {
            open.heading.clone()
        };
        list = list.push(
            row![
                button(self.words("Back").size(self.scaled(12))).on_press(Message::CloseLikedBy),
                self.words(status).size(self.scaled(11)).color(dim),
            ]
            .spacing(self.spaced(8))
            .align_y(iced::Alignment::Center),
        );
        for person in &open.people {
            let name = person
                .display_name
                .clone()
                .unwrap_or_else(|| person.handle.clone());
            list = list.push(
                row![
                    self.words(name).size(self.scaled(13)),
                    self.words(format!("@{}", person.handle))
                        .size(self.scaled(11))
                        .color(dim),
                ]
                .spacing(self.spaced(8)),
            );
        }
        // A list that did not load has no claim to being empty.
        if open.people.is_empty() && !open.loading && !self.problem.about(ProblemKind::LikedBy) {
            list = list.push(self.words("Nobody is shown here yet.").color(dim));
        }
        if open.cursor.is_some() {
            list = list.push(button("More").on_press(Message::MoreLikedBy));
        }
        list.into()
    }

    /// What other people did, newest first: who did it, what they did, and the post it happened
    /// to where the network sends one.
    fn notifications_view(&self, dim: iced::Color) -> Element<'_, Message> {
        let Some(open) = &self.notifications else {
            return self.timeline_view(dim);
        };
        let mut list = Column::new().spacing(self.spaced(6));
        let status = if open.loading {
            "Loading notifications...".to_owned()
        } else {
            "Notifications".to_owned()
        };
        list = list.push(
            row![
                button(self.words("Back").size(self.scaled(12)))
                    .on_press(Message::CloseNotifications),
                self.words(status).size(self.scaled(11)).color(dim),
            ]
            .spacing(self.spaced(8))
            .align_y(iced::Alignment::Center),
        );
        for note in &open.items {
            let mut body = Column::new().spacing(self.spaced(2));
            body = body.push(
                self.words(notification_line(note.kind, note.actor.as_ref()))
                    .size(self.scaled(13)),
            );
            if let Some(post) = &note.post {
                body = body.push(rich_text(self.post_spans(&post.text)).size(self.scaled(12)));
            }
            list = list.push(container(body).padding([self.spaced(6), 0.0]));
        }
        // A list that did not load has no claim to being empty.
        if open.items.is_empty() && !open.loading && !self.problem.about(ProblemKind::Notifications)
        {
            list = list.push(self.words("Nothing has happened yet.").color(dim));
        }
        if open.cursor.is_some() {
            list = list.push(button("Older notifications").on_press(Message::MoreNotifications));
        }
        list.into()
    }

    /// The box for answering one post, drawn above whatever the window is showing so a reply can be
    /// written with the post it answers still on screen.
    fn reply_box<'a>(&'a self, reply: &'a ReplyDraft, dim: iced::Color) -> Element<'a, Message> {
        let mut send = button(self.words(if reply.sending { "Sending..." } else { "Reply" }));
        if !reply.sending && !reply.text.trim().is_empty() {
            send = send.on_press(Message::SendReply);
        }
        column![
            row![
                self.words(reply_prompt(&reply.post))
                    .size(self.scaled(11))
                    .color(dim),
                container(self.words("")).width(Length::Fill),
                button(self.words("Cancel").size(self.scaled(12)))
                    .style(button::text)
                    .on_press(Message::CancelReply),
            ]
            .spacing(self.spaced(8))
            .align_y(iced::Alignment::Center),
            text_input("Write a reply", &reply.text)
                .on_input(Message::ReplyText)
                .on_submit(Message::SendReply),
            row![container(self.words("")).width(Length::Fill), send,].spacing(self.spaced(6)),
        ]
        .spacing(self.spaced(6))
        .into()
    }

    /// Asks for the open thread again, so a reply that just went out appears where it belongs.
    fn reload_thread(&self) -> Task<Message> {
        let (Some(hub), Some(open)) = (self.hub.clone(), self.thread.as_ref()) else {
            return Task::none();
        };
        let account = open.account.clone();
        let focus = open.focus.clone();
        Task::perform(
            async move {
                hub.thread(&account, &focus)
                    .await
                    .map(Box::new)
                    .map_err(|e| e.to_string())
            },
            Message::Thread,
        )
    }

    /// The open thread: the posts above the one that was opened, that post, and the replies under
    /// it, each reply indented one step further than the post it answers.
    fn thread_view(&self, dim: iced::Color) -> Element<'_, Message> {
        let Some(open) = &self.thread else {
            return self.timeline_view(dim);
        };
        let mut list = Column::new().spacing(self.spaced(0));
        let status = if open.loading {
            "Loading the thread...".to_owned()
        } else {
            format!("Thread on @{}", open.focus.author.handle)
        };
        list = list.push(
            row![
                button(self.words("Back").size(self.scaled(12))).on_press(Message::CloseThread),
                self.words(status).size(self.scaled(11)).color(dim),
            ]
            .spacing(self.spaced(8))
            .align_y(iced::Alignment::Center),
        );
        for (index, (depth, node)) in open.flat.iter().enumerate() {
            let indent = self.spaced(18) * f32::from(*depth);
            let line: Element<'_, Message> = match node {
                ThreadNode::Post { post } => {
                    container(self.post_view(Slot::Thread(index), post, dim))
                        .padding(iced::Padding {
                            top: 0.0,
                            right: 0.0,
                            bottom: 0.0,
                            left: indent,
                        })
                        .into()
                }
                ThreadNode::Deleted => self
                    .words("This post was deleted.")
                    .size(self.scaled(12))
                    .color(dim)
                    .into(),
                ThreadNode::Blocked => self
                    .words("This post is from an account you blocked.")
                    .size(self.scaled(12))
                    .color(dim)
                    .into(),
                ThreadNode::NotFound => self
                    .words("This post is not available.")
                    .size(self.scaled(12))
                    .color(dim)
                    .into(),
            };
            list = list.push(line);
        }
        list.into()
    }

    /// The account and post a set of buttons belongs to, whether the buttons are in the home list or
    /// in the thread.
    fn post_at(&self, slot: Slot) -> Option<(AccountId, Post)> {
        match slot {
            Slot::Home(index) => self.items.get(index).cloned(),
            Slot::Thread(index) => {
                let open = self.thread.as_ref()?;
                match open.flat.get(index)? {
                    (_, ThreadNode::Post { post }) => {
                        Some((open.account.clone(), (**post).clone()))
                    }
                    _ => None,
                }
            }
            Slot::Search(index) => {
                let post = self.results.as_ref()?.posts.get(index)?.clone();
                Some((self.accounts.first()?.id.clone(), post))
            }
            Slot::Profile(index) => {
                let open = self.profile.as_ref()?;
                let post = open.posts.get(index)?.clone();
                Some((open.account.clone(), post))
            }
        }
    }

    /// Puts the post the server answered with back where its buttons were.
    fn replace_post(&mut self, slot: Slot, post: Post) {
        match slot {
            Slot::Home(index) => {
                if let Some(held) = self.items.get_mut(index) {
                    held.1 = post;
                }
            }
            Slot::Thread(index) => {
                if let Some(open) = &mut self.thread {
                    if let Some((_, ThreadNode::Post { post: held })) = open.flat.get_mut(index) {
                        **held = post;
                    }
                }
            }
            Slot::Search(index) => {
                if let Some(results) = &mut self.results {
                    if let Some(held) = results.posts.get_mut(index) {
                        *held = post;
                    }
                }
            }
            Slot::Profile(index) => {
                if let Some(open) = &mut self.profile {
                    if let Some(held) = open.posts.get_mut(index) {
                        *held = post;
                    }
                }
            }
        }
    }

    fn post_view<'a>(
        &'a self,
        slot: Slot,
        post: &'a Post,
        dim: iced::Color,
    ) -> Element<'a, Message> {
        let name = post
            .author
            .display_name
            .clone()
            .unwrap_or_else(|| post.author.handle.clone());
        let boost = if post.network == Network::Bluesky {
            "repost"
        } else {
            "boost"
        };
        let mut body = column![row![
            self.words(name).size(self.scaled(13)),
            self.words(format!("@{}", post.author.handle))
                .size(self.scaled(12))
                .color(dim),
        ]
        .spacing(self.spaced(8)),]
        .spacing(self.spaced(4));
        if let Some(by) = &post.boosted_by {
            body = body.push(
                self.words(format!(
                    "{} boosted",
                    by.display_name.clone().unwrap_or_else(|| by.handle.clone())
                ))
                .size(self.scaled(11))
                .color(dim),
            );
        }
        if let Some(cw) = &post.content_warning {
            body = body.push(
                self.words(format!("CW: {}", cw.text))
                    .color(color(self.theme.colors.warn)),
            );
        } else {
            body = body.push(rich_text(self.post_spans(&post.text)).size(self.scaled(13)));
        }
        let like = if post.viewer.liked {
            Interaction::Unlike
        } else {
            Interaction::Like
        };
        let share = if post.viewer.boosted {
            Interaction::Unboost
        } else {
            Interaction::Boost
        };
        let boost_label = if self.theme.show_counts {
            format!("{boost} {}", post.counts.boosts)
        } else {
            boost.to_owned()
        };
        let like_label = if self.theme.show_counts {
            format!("like {}", post.counts.likes)
        } else {
            "like".to_owned()
        };
        let mut actions = row![
            button(self.words("reply").size(self.scaled(12)))
                .style(button::text)
                .on_press(Message::StartReply(slot)),
            button(self.words(boost_label).size(self.scaled(12)))
                .style(if post.viewer.boosted {
                    button::primary
                } else {
                    button::text
                })
                .on_press(Message::Act(slot, share)),
            button(self.words(like_label).size(self.scaled(12)))
                .style(if post.viewer.liked {
                    button::primary
                } else {
                    button::text
                })
                .on_press(Message::Act(slot, like)),
        ]
        // Wide enough that a click which misses one action lands on nothing. At eight the like
        // button and the thread link were a few pixels apart, and clicks aimed at thread toggled
        // like instead, which the server log showed as a favourite followed by an unfavourite.
        .spacing(self.spaced(22));
        if let Slot::Home(index) = slot {
            actions = actions.push(
                button(self.words("thread").size(self.scaled(12)))
                    .style(button::text)
                    .on_press(Message::OpenThread(index)),
            );
        }
        // A count of zero has nobody behind it, so the control that shows who liked a post is
        // drawn only when there is a name to show.
        if offers_liked_by(post) {
            actions = actions.push(
                button(self.words("liked by").size(self.scaled(12)))
                    .style(button::text)
                    .on_press(Message::LikedBy(slot)),
            );
        }
        body = body.push(actions);
        container(body)
            .padding([self.spaced(10), 0.0])
            .width(Length::Fill)
            .into()
    }
}

/// The theme the saved choices describe. A preset that will not parse falls back to the default,
/// and an accent that will not parse leaves the preset's own.
fn theme_for(prefs: &Prefs) -> Theme {
    if !prefs.custom.is_empty() {
        if let Ok(theme) = Theme::from_json(&prefs.custom) {
            return theme;
        }
    }
    let plain = Theme::preset(prefs.preset()).unwrap_or_else(|_| unreachable_theme());
    let mut theme = match prefs.accent.as_deref() {
        Some(hex) => Theme::preset(prefs.preset())
            .and_then(|theme| theme.with_accent(hex))
            .unwrap_or(plain),
        None => plain,
    };
    theme.radii = prefs.radii();
    theme
}

/// What a failure looks like to the person reading the window. The detail, with its
/// account id and status code, goes to the log instead of onto the screen.
fn plain_problem(e: &kokofeed_core::CoreError) -> String {
    use kokofeed_core::CoreError as E;
    match e {
        E::Mastodon(m) => mastodon_problem(m),
        E::Bluesky(a) => bluesky_problem(a),
        E::Secrets(_) => {
            "The system keystore didn't answer, so this account can't be used right now.".to_owned()
        }
        E::UnknownAccount => "That account is no longer signed in.".to_owned(),
        E::Corrupt(_) => {
            "The saved sign-in for this account is damaged, so it has to be added again.".to_owned()
        }
        E::Duplicate => "That account is already added.".to_owned(),
        E::Unsupported(what) => format!("That is not available here: {what}."),
        E::MissingRecord => {
            "That post has no record to undo, so refresh the timeline first.".to_owned()
        }
    }
}

/// The two halves of a failure: the sentence a person reads, and the plumbing under it.
///
/// Failures are written with the sentence first and the detail after a colon, so the window shows
/// the sentence and keeps the rest one click away. A failure with no colon has nothing to hide.
/// The sentence a person reads, and the technical rest behind the details button.
///
/// A file the person chose to keep, which cannot be read or written, is not a technical detail:
/// the sentence names the file and says what to do about it, so it is shown whole rather than
/// filed behind a disclosure. The store's own wording puts that sentence after its colon, and
/// hiding it there left the window saying only "The secure store failed" at the moment the file
/// was the whole story.
fn split_problem(problem: &str) -> (&str, Option<&str>) {
    let text = problem.trim();
    const FILE_STORE: &str = "The secure store failed: ";
    if let Some(rest) = text.strip_prefix(FILE_STORE) {
        let file_sentence = rest.contains("Move that file aside")
            || rest.contains("cannot be read")
            || rest.contains("cannot be written")
            || rest.contains("cannot be replaced")
            || rest.contains("cannot be made private");
        if file_sentence {
            return (rest.trim(), None);
        }
    }
    match text.find(": ") {
        Some(at) => {
            let sentence = text[..at].trim();
            let detail = text[at + 2..].trim();
            if sentence.is_empty() || detail.is_empty() {
                (text, None)
            } else {
                (sentence, Some(detail))
            }
        }
        None => (text, None),
    }
}

/// What a refused request means, by class. The status code stays in the log.
fn refused(status: u16) -> String {
    match status {
        401 | 403 => {
            "That server would not let this app in. Check the sign-in details and try again."
                .to_owned()
        }
        404 => "That server has nothing at that address. Check the address.".to_owned(),
        422 => "That server would not accept this. Check what was sent.".to_owned(),
        429 => "That server is asking this app to slow down. Try again in a moment.".to_owned(),
        500..=599 => "That server is having trouble. Try again in a moment.".to_owned(),
        _ => "That server refused this request.".to_owned(),
    }
}

fn net_problem(e: &kokofeed_http::NetError) -> String {
    use kokofeed_http::NetError as N;
    match e {
        N::Unreachable(_) => {
            "Couldn't reach that server. It may be offline, or the address may have changed."
                .to_owned()
        }
        N::NoSuchAddress(_) | N::Refused(_) | N::NotSent(_) | N::Certificate(_) => advised(e),
        N::Timeout => "That server took too long to answer. Try again.".to_owned(),
        N::BlockedAddress => {
            "That address is not a host this app can connect to. Check the server name.".to_owned()
        }
        N::InvalidUrl => "That does not look like a web address.".to_owned(),
        N::RateLimited { retry_after_secs } => format!(
            "That server is asking this app to slow down. Try again in {retry_after_secs} seconds."
        ),
        N::Redirected => "That server redirected somewhere this app will not follow.".to_owned(),
        N::TooLarge { .. } => "That server's answer was too large for this app to read.".to_owned(),
    }
}

fn mastodon_problem(e: &kokofeed_mastodon::MastodonError) -> String {
    use kokofeed_mastodon::MastodonError as M;
    match e {
        M::Net(net) => net_problem(net),
        M::Http { status, .. } => refused(*status),
        M::SessionEnded => {
            "That server no longer accepts this sign-in, so sign in again.".to_owned()
        }
        M::NotMastodon => "That address does not look like a Mastodon server.".to_owned(),
        M::StateMismatch => {
            "That sign-in answer did not belong to this request, so it was ignored. Start again."
                .to_owned()
        }
        M::Denied(reason) => format!("The server declined the sign-in: {reason}."),
        M::Unsupported(what) => format!("That is not available on Mastodon: {what}."),
        M::BadPush(_) => {
            "A push message could not be read, so notifications may be behind.".to_owned()
        }
        M::BadResponse(_) => {
            "The server sent something this app could not read. Try again.".to_owned()
        }
    }
}

fn bluesky_problem(e: &kokofeed_atproto::AtprotoError) -> String {
    use kokofeed_atproto::AtprotoError as A;
    match e {
        A::Net(net) => net_problem(net),
        A::Http { status, .. } => refused(*status),
        A::SessionEnded => "That server no longer accepts this sign-in, so sign in again.".to_owned(),
        A::InvalidHandle => "That does not look like a Bluesky handle.".to_owned(),
        A::InvalidDid => "That is not a valid Bluesky account identifier.".to_owned(),
        A::HandleNotFound => "No Bluesky account was found for that handle.".to_owned(),
        A::IdentityMismatch(_) => {
            "That handle points at a different account than the server returned, so it was not used."
                .to_owned()
        }
        A::NoPds => "That account does not name the server that hosts it.".to_owned(),
        A::BadResponse(_) => {
            "The server sent something this app could not read. Try again.".to_owned()
        }
        A::UnsupportedServer(_) => {
            "That server cannot be used safely with this app.".to_owned()
        }
        A::StateMismatch => {
            "That sign-in answer did not belong to this request, so it was ignored. Start again."
                .to_owned()
        }
        A::IssuerMismatch => {
            "That sign-in answer came from a different server than expected, so it was ignored."
                .to_owned()
        }
        A::Denied(reason) => format!("The server declined the sign-in: {reason}."),
        A::Persist(_) => "The new sign-in could not be saved, so it was not used.".to_owned(),
        A::InvalidPost(_) => "That post cannot be sent as written.".to_owned(),
    }
}

/// The built-in theme is checked by a test, so a failure here means the build is broken.
fn unreachable_theme() -> Theme {
    std::process::abort()
}

#[cfg(test)]
mod store_notice_tests {
    use super::{SignInFailure, StoreNotice};
    use kokofeed_core::CoreError;

    #[test]
    fn a_keystore_failure_is_standing_and_says_what_to_start() {
        let e = CoreError::Secrets(kokofeed_core::SecretError("no service".to_owned()));
        let failure = SignInFailure::from_core(&e);
        assert!(failure.store);
        let mut notice = StoreNotice::default();
        notice.raised();
        let words = notice.words().unwrap_or_default();
        assert!(words.contains("gnome-keyring"), "{words}");
        assert!(words.contains("cannot be saved"), "{words}");
    }

    #[test]
    fn the_standing_line_goes_when_the_store_answers_even_if_something_else_failed() {
        let mut notice = StoreNotice::default();
        notice.raised();
        // The message line is a separate field, so an unrelated failure stays where it is.
        let message_line = "Couldn't reach that server. Check the connection and try again.";
        notice.cleared();
        assert!(notice.words().is_none());
        assert!(message_line.contains("Couldn't reach"));
    }

    #[test]
    fn another_failure_is_only_news_and_leaves_the_standing_line_alone() {
        let e = CoreError::Duplicate;
        let failure = SignInFailure::from_core(&e);
        assert!(!failure.store);
        let mut notice = StoreNotice::default();
        notice.raised();
        // Nothing a plain failure does touches the standing line; only a keystore call that works
        // clears it.
        assert!(notice.words().is_some());
        notice.cleared();
        assert!(notice.words().is_none());
    }
}

#[cfg(test)]
mod plain_problem_tests {
    use super::plain_problem;
    use kokofeed_core::CoreError;

    #[test]
    fn a_refused_sign_in_is_not_reported_as_an_unreachable_server() {
        let e = CoreError::Mastodon(kokofeed_mastodon::MastodonError::Http {
            status: 401,
            message: "Invalid credentials".to_owned(),
        });
        let text = plain_problem(&e);
        assert!(text.contains("would not let this app in"), "{text}");
        assert!(!text.contains("reach"), "{text}");
    }

    #[test]
    fn a_server_that_could_not_be_reached_says_so() {
        let e = CoreError::Mastodon(kokofeed_mastodon::MastodonError::Net(
            kokofeed_http::NetError::Unreachable("connection refused".to_owned()),
        ));
        assert!(plain_problem(&e).contains("Couldn't reach that server"));
    }

    #[test]
    fn an_ended_session_asks_for_a_new_sign_in() {
        let e = CoreError::Bluesky(kokofeed_atproto::AtprotoError::SessionEnded);
        assert!(plain_problem(&e).contains("sign in again"));
    }

    #[test]
    fn a_hashtag_answer_is_not_nothing_found() {
        use super::{nothing_found, SearchPage};
        let page = SearchPage {
            people: Vec::new(),
            posts: Vec::new(),
            hashtags: vec!["rust".to_owned()],
            cursor: None,
        };
        assert!(
            !nothing_found(&page),
            "a hashtag answer is not an empty answer"
        );
        let empty = SearchPage {
            people: Vec::new(),
            posts: Vec::new(),
            hashtags: Vec::new(),
            cursor: None,
        };
        assert!(
            nothing_found(&empty),
            "an answer with nothing in it is nothing found"
        );
    }

    #[test]
    fn a_broken_server_says_to_try_again_later() {
        let e = CoreError::Bluesky(kokofeed_atproto::AtprotoError::Http {
            status: 503,
            error: "ServiceUnavailable".to_owned(),
            message: String::new(),
        });
        assert!(plain_problem(&e).contains("having trouble"));
    }

    #[test]
    fn no_sentence_carries_a_status_code() {
        for status in [401u16, 403, 404, 422, 429, 500, 418] {
            let e = CoreError::Mastodon(kokofeed_mastodon::MastodonError::Http {
                status,
                message: "Invalid credentials".to_owned(),
            });
            let text = plain_problem(&e);
            assert!(!text.contains(&status.to_string()), "{status}: {text}");
        }
    }
}

/// What the button on a profile says and does, from how the account already relates to the person.
/// A post on its own, with the text trimmed. Nothing when there is no text, so an empty box cannot
/// be sent as a post.
fn post_outgoing(draft: &str, stamp: u128) -> Option<Outgoing> {
    let text = draft.trim().to_owned();
    if text.is_empty() {
        return None;
    }
    Some(Outgoing {
        text,
        reply_to: None,
        content_warning: None,
        idempotency_key: format!("kokofeed-desktop-{stamp}"),
    })
}

/// A reply, with the post it answers carried along. Nothing when there is no text, for the same
/// reason as a post. The retry key says which kind of send it was, so a retried reply can never be
/// answered with the post sent a moment earlier.
fn reply_outgoing(reply: &ReplyDraft, stamp: u128) -> Option<Outgoing> {
    let text = reply.text.trim().to_owned();
    if text.is_empty() {
        return None;
    }
    Some(Outgoing {
        text,
        reply_to: Some(reply.post.clone()),
        content_warning: None,
        idempotency_key: format!("kokofeed-desktop-reply-{stamp}"),
    })
}

/// The line above the reply box: who is being answered.
fn reply_prompt(post: &Post) -> String {
    let name = post
        .author
        .display_name
        .clone()
        .unwrap_or_else(|| post.author.handle.clone());
    format!("Replying to {name}")
}

/// The heading over the people who liked a post: the count the timeline already showed, said out
/// loud, so the list and the number on the post cannot disagree about how many there are.
fn liked_heading(post: &Post) -> String {
    let count = post.counts.likes;
    if count == 1 {
        "Liked by 1 person".to_owned()
    } else {
        format!("Liked by {count} people")
    }
}

/// Whether a post offers the list at all. A count of zero has nobody behind it.
fn offers_liked_by(post: &Post) -> bool {
    post.counts.likes > 0
}

/// Who did it, in the words the window uses for them. An account with no display name is named by
/// its handle, and a notification with no actor says so rather than leaving a gap.
fn notification_actor(actor: Option<&Profile>) -> String {
    match actor {
        Some(profile) => profile
            .display_name
            .clone()
            .unwrap_or_else(|| profile.handle.clone()),
        None => "Someone".to_owned(),
    }
}

/// What a notification says in one line. Each kind has its own words, so two kinds never read the
/// same, and a kind the app has no word for says what it is instead of being dropped.
fn notification_line(kind: NotificationKind, actor: Option<&Profile>) -> String {
    let who = notification_actor(actor);
    match kind {
        NotificationKind::Mention => format!("{who} mentioned you"),
        NotificationKind::Reply => format!("{who} replied to your post"),
        NotificationKind::Quote => format!("{who} quoted your post"),
        NotificationKind::Like => format!("{who} liked your post"),
        NotificationKind::Boost => format!("{who} boosted your post"),
        NotificationKind::Follow => format!("{who} followed you"),
        NotificationKind::FollowRequest => format!("{who} asked to follow you"),
        NotificationKind::Poll => "A poll you voted in has ended".to_owned(),
        NotificationKind::PostUpdate => format!("{who} edited a post"),
        NotificationKind::NewPost => format!("{who} posted"),
        NotificationKind::Other => format!("{who} did something this window has no word for"),
    }
}

/// Said when the reply went out but the server's own thread answer does not hold it yet. The
/// window says so rather than drawing a thread that looks as though the reply was lost.
const REPLY_NOT_IN_THREAD: &str = "Your reply went out. This thread has not caught up yet, so it is not shown here; open the post again to see it.";

/// Whether a thread answer holds a post.
fn thread_shows(flat: &[(u8, ThreadNode)], id: &RemoteId) -> bool {
    flat.iter().any(|(_, node)| match node {
        ThreadNode::Post { post } => &post.id == id,
        _ => false,
    })
}

/// The tabs a profile shows, in the order the window draws them.
const PROFILE_TABS: [ProfileView; 3] =
    [ProfileView::Posts, ProfileView::Replies, ProfileView::Media];

/// What a tab is called on screen.
fn tab_label(view: ProfileView) -> &'static str {
    match view {
        ProfileView::Posts => "Posts",
        ProfileView::Replies => "Replies",
        ProfileView::Media => "Media",
    }
}

/// The feed one tab asks for. The tab is part of the feed, so pressing a tab is a different
/// request and not the same list under another name.
fn profile_feed(id: &RemoteId, view: ProfileView) -> FeedKind {
    FeedKind::Profile {
        id: id.clone(),
        view,
    }
}

/// The tab a press asks for, or none when the press is on the tab already showing: asking again
/// would spend a request to redraw the list that is already there.
fn tab_press(current: ProfileView, pressed: ProfileView) -> Option<ProfileView> {
    (current != pressed).then_some(pressed)
}

/// What a tab says when it has nothing to draw. Each tab names what it was looking for, so an
/// empty Replies tab is not read as an account with nothing to say.
fn empty_tab(view: ProfileView) -> &'static str {
    match view {
        ProfileView::Posts => "No posts here yet.",
        ProfileView::Replies => "No replies here yet.",
        ProfileView::Media => "No media here yet.",
    }
}

fn follow_choice(viewer: &ProfileViewer) -> (&'static str, Relation) {
    if viewer.following {
        ("unfollow", Relation::Unfollow)
    } else if viewer.requested {
        ("cancel request", Relation::Unfollow)
    } else {
        ("follow", Relation::Follow)
    }
}

/// The label, the action and whether the control is drawn as pressed, for muting this person. A
/// person you have muted gets the control that undoes it in the same place, so the state is
/// something the window shows rather than something the person has to remember.
fn mute_choice(viewer: &ProfileViewer) -> (&'static str, Relation, bool) {
    if viewer.muted {
        ("unmute", Relation::Unmute, true)
    } else {
        ("mute", Relation::Mute, false)
    }
}

/// The same three things for blocking, which is the heavier of the two: it is drawn as pressed when
/// the account is blocked, so a block is never invisible in the window that made it.
fn block_choice(viewer: &ProfileViewer) -> (&'static str, Relation, bool) {
    if viewer.blocked {
        ("unblock", Relation::Unblock, true)
    } else {
        ("block", Relation::Block, false)
    }
}

/// What the window says about a block, in either direction, because each one changes what the
/// person can see and neither is obvious from a pressed button.
fn block_note(viewer: &ProfileViewer) -> Option<&'static str> {
    if viewer.blocked {
        Some("You have blocked this account, so its posts are kept out of your timelines.")
    } else if viewer.blocked_by {
        Some("This account has blocked you, so some of what it posts may not reach you.")
    } else {
        None
    }
}

/// The line under the button when the follow is a request the account has not accepted yet, so a
/// button that changed its name is not the only sign of what happened. Nothing once it is accepted.
fn pending_note(viewer: &ProfileViewer) -> Option<&'static str> {
    if viewer.requested && !viewer.following {
        Some("This account has to approve the request before the follow counts.")
    } else {
        None
    }
}

/// Every post in a thread in reading order, with how deep it sits: the chain above the post, the
/// post itself, then the replies under it, depth first.
fn flatten_thread(thread: &Thread) -> Vec<(u8, ThreadNode)> {
    let mut flat: Vec<(u8, ThreadNode)> = thread
        .ancestors
        .iter()
        .map(|node| (0, node.clone()))
        .collect();
    flat.push((0, thread.focus.clone()));
    push_replies(&thread.replies, 1, &mut flat);
    flat
}

/// The replies under a post, and the replies under those. A reply nests at most six steps in, so a
/// long argument stays readable in a window that is 640 wide.
fn push_replies(replies: &[ThreadReply], depth: u8, flat: &mut Vec<(u8, ThreadNode)>) {
    for reply in replies {
        flat.push((depth.min(6), reply.node.clone()));
        push_replies(&reply.replies, depth.saturating_add(1), flat);
    }
}

/// The post's text as spans, so a mention, a hashtag and a link each draw in the colour the design
/// system gives them. Free functions rather than methods, so a test can call them without a window.
fn post_spans<'a>(
    text: &'a RichText,
    ink: iced::Color,
    mention: iced::Color,
    link: iced::Color,
) -> Vec<Span<'a>> {
    let mut spans = Vec::new();
    for (i, block) in text.blocks.iter().enumerate() {
        if i > 0 {
            spans.push(Span::new("\n\n").color(ink));
        }
        push_block(&mut spans, block, ink, mention, link);
    }
    spans
}

fn push_block<'a>(
    out: &mut Vec<Span<'a>>,
    block: &'a Block,
    ink: iced::Color,
    mention: iced::Color,
    link: iced::Color,
) {
    match block {
        Block::Paragraph { inlines } => push_inlines(out, inlines, ink, mention, link),
        Block::Quote { blocks } => {
            for (i, inner) in blocks.iter().enumerate() {
                if i > 0 {
                    out.push(Span::new("\n\n").color(ink));
                }
                push_block(out, inner, ink, mention, link);
            }
        }
        Block::Code { text } => out.push(Span::new(text.as_str()).color(ink)),
        Block::List { ordered, items } => {
            for (n, item) in items.iter().enumerate() {
                if n > 0 {
                    out.push(Span::new("\n").color(ink));
                }
                let marker = if *ordered {
                    format!("{}. ", n + 1)
                } else {
                    "\u{2022} ".to_owned()
                };
                out.push(Span::new(marker).color(ink));
                push_inlines(out, item, ink, mention, link);
            }
        }
    }
}

fn push_inlines<'a>(
    out: &mut Vec<Span<'a>>,
    inlines: &'a [Inline],
    ink: iced::Color,
    mention: iced::Color,
    link: iced::Color,
) {
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } => out.push(Span::new(text.as_str()).color(ink)),
            Inline::LineBreak => out.push(Span::new("\n").color(ink)),
            Inline::Mention { label, .. } => out.push(Span::new(label.as_str()).color(mention)),
            Inline::Hashtag { tag, .. } => out.push(Span::new(format!("#{tag}")).color(mention)),
            Inline::Link { text, .. } => out.push(Span::new(text.as_str()).color(link)),
            Inline::Emoji { shortcode, .. } => {
                out.push(Span::new(format!(":{shortcode}:")).color(ink))
            }
        }
    }
}

#[cfg(test)]
mod rich_text_tests {
    use super::*;
    use kokofeed_model::{Block, Inline, RichText, TextStyle};

    fn plain(text: &str) -> Inline {
        Inline::Text {
            text: text.to_owned(),
            style: TextStyle::default(),
        }
    }

    #[test]
    fn a_mention_a_hashtag_and_a_link_each_draw_in_their_own_colour() {
        let text = RichText {
            blocks: vec![Block::Paragraph {
                inlines: vec![
                    plain("hello "),
                    Inline::Mention {
                        label: "@ana".into(),
                        target: "https://example.social/@ana".into(),
                    },
                    plain(" "),
                    Inline::Hashtag {
                        tag: "rust".into(),
                        target: "https://example.social/tags/rust".into(),
                    },
                    plain(" "),
                    Inline::Link {
                        text: "example.com".into(),
                        url: "https://example.com/x".into(),
                    },
                ],
            }],
        };
        let ink = iced::Color::from_rgb(0.1, 0.1, 0.1);
        let mention = iced::Color::from_rgb(0.9, 0.7, 0.2);
        let link = iced::Color::from_rgb(0.4, 0.6, 0.9);
        let spans = post_spans(&text, ink, mention, link);

        let texts: Vec<String> = spans.iter().map(|s| s.text.to_string()).collect();
        assert_eq!(
            texts,
            vec!["hello ", "@ana", " ", "#rust", " ", "example.com"]
        );
        let drawn = |i: usize| spans.get(i).and_then(|span| span.color);
        assert_eq!(drawn(0), Some(ink), "plain text draws in the ink colour");
        assert_eq!(
            drawn(1),
            Some(mention),
            "the mention draws in the mention colour"
        );
        assert_eq!(
            drawn(3),
            Some(mention),
            "the hashtag draws in the mention colour"
        );
        assert_eq!(drawn(5), Some(link), "the link draws in the accent");
    }
}

#[cfg(test)]
mod thread_tests {
    use super::*;
    use kokofeed_model::{
        Counts, Network, PostViewer, Profile, ProfileViewer, RemoteId, Timestamp, Visibility,
    };

    fn post(id: &str) -> Post {
        Post {
            network: Network::Mastodon,
            id: RemoteId(id.to_owned()),
            cid: None,
            url: None,
            author: Profile {
                network: Network::Mastodon,
                remote_id: RemoteId("1".to_owned()),
                handle: "ana".to_owned(),
                display_name: None,
                avatar_url: None,
                banner_url: None,
                bio: None,
                followers: None,
                following: None,
                posts: None,
                is_bot: false,
                viewer: ProfileViewer::default(),
                labels: Vec::new(),
            },
            created_at: Timestamp(0),
            edited_at: None,
            text: RichText::from_plain(id),
            languages: Vec::new(),
            content_warning: None,
            media: Vec::new(),
            card: None,
            poll: None,
            quote: None,
            reply: None,
            boosted_by: None,
            visibility: Visibility::Public,
            counts: Counts::default(),
            viewer: PostViewer::default(),
            labels: Vec::new(),
        }
    }

    fn node(id: &str) -> ThreadNode {
        ThreadNode::Post {
            post: Box::new(post(id)),
        }
    }

    fn name(node: &ThreadNode) -> String {
        match node {
            ThreadNode::Post { post } => post.id.0.clone(),
            ThreadNode::Deleted => "deleted".to_owned(),
            ThreadNode::Blocked => "blocked".to_owned(),
            ThreadNode::NotFound => "not found".to_owned(),
        }
    }

    fn thread() -> Thread {
        Thread {
            ancestors: vec![node("root"), ThreadNode::Deleted],
            focus: node("focus"),
            replies: vec![
                ThreadReply {
                    node: node("reply-a"),
                    replies: vec![ThreadReply {
                        node: node("reply-a1"),
                        replies: Vec::new(),
                    }],
                },
                ThreadReply {
                    node: node("reply-b"),
                    replies: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn a_thread_reads_above_the_post_then_the_post_then_its_replies() {
        let flat = flatten_thread(&thread());
        let order: Vec<String> = flat.iter().map(|(_, n)| name(n)).collect();
        assert_eq!(
            order,
            vec!["root", "deleted", "focus", "reply-a", "reply-a1", "reply-b"],
            "the thread is in reading order"
        );
    }

    #[test]
    fn a_reply_sits_one_step_further_in_than_the_post_it_answers() {
        let flat = flatten_thread(&thread());
        let depths: Vec<u8> = flat.iter().map(|(d, _)| *d).collect();
        assert_eq!(
            depths,
            vec![0, 0, 0, 1, 2, 1],
            "each reply nests under its parent"
        );
    }

    #[test]
    fn a_post_that_is_gone_keeps_its_place_in_the_thread() {
        let flat = flatten_thread(&thread());
        let second = flat.get(1).map(|(_, node)| name(node));
        assert_eq!(
            second.as_deref(),
            Some("deleted"),
            "the gap is kept where it happened"
        );
    }
}

#[cfg(test)]
mod problem_tests {
    use super::split_problem;

    #[test]
    fn the_sentence_is_what_comes_before_the_first_colon() {
        assert_eq!(
            split_problem("Could not reach the server: error sending request: unexpected-eof"),
            (
                "Could not reach the server",
                Some("error sending request: unexpected-eof")
            )
        );
    }

    #[test]
    fn a_failure_with_nothing_technical_has_no_disclosure() {
        assert_eq!(
            split_problem("That account is no longer signed in."),
            ("That account is no longer signed in.", None)
        );
    }

    #[test]
    fn a_url_in_the_sentence_is_not_cut_at_its_colon() {
        assert_eq!(
            split_problem("Could not reach https://example.social: the server refused"),
            (
                "Could not reach https://example.social",
                Some("the server refused")
            )
        );
    }

    #[test]
    fn a_file_store_sentence_is_not_hidden_behind_the_details() {
        let (sentence, detail) = split_problem(
            "The secure store failed: /home/x/secrets.kokofeed line 1 is not something Kokofeed wrote. Move that file aside and sign in again.",
        );
        assert_eq!(detail, None, "the file sentence should be the sentence");
        assert!(
            sentence.contains("line 1") && sentence.contains("Move that file aside"),
            "the sentence was {sentence}"
        );
        let (sentence, detail) = split_problem(
            "The secure store failed: /home/x/secrets.kokofeed cannot be read: Permission denied (os error 13). Kokofeed will not replace a file it cannot read.",
        );
        assert_eq!(detail, None, "the file sentence should be the sentence");
        assert!(
            sentence.contains("cannot be read") && sentence.contains("will not replace"),
            "the sentence was {sentence}"
        );
    }

    #[test]
    fn an_empty_detail_hides_nothing() {
        assert_eq!(
            split_problem("Something went wrong: "),
            ("Something went wrong:", None)
        );
    }
}

#[cfg(test)]
mod follow_tests {
    use super::*;

    #[test]
    fn a_person_you_do_not_follow_offers_follow() {
        let viewer = ProfileViewer::default();
        assert_eq!(follow_choice(&viewer), ("follow", Relation::Follow));
    }

    #[test]
    fn a_person_you_follow_offers_unfollow() {
        let viewer = ProfileViewer {
            following: true,
            ..ProfileViewer::default()
        };
        assert_eq!(follow_choice(&viewer), ("unfollow", Relation::Unfollow));
    }

    #[test]
    fn a_pending_request_says_the_account_has_to_approve_it() {
        let viewer = ProfileViewer {
            requested: true,
            ..ProfileViewer::default()
        };
        assert_eq!(
            pending_note(&viewer),
            Some("This account has to approve the request before the follow counts.")
        );
    }

    #[test]
    fn an_accepted_follow_has_no_note_under_the_button() {
        let viewer = ProfileViewer {
            following: true,
            ..ProfileViewer::default()
        };
        assert_eq!(pending_note(&viewer), None);
        assert_eq!(pending_note(&ProfileViewer::default()), None);
    }

    #[test]
    fn a_follow_the_person_has_not_accepted_offers_cancelling_it() {
        let viewer = ProfileViewer {
            requested: true,
            ..ProfileViewer::default()
        };
        assert_eq!(
            follow_choice(&viewer),
            ("cancel request", Relation::Unfollow)
        );
    }
}

/// The sentence a failure should say, from the one table in `kokofeed_http` that owns it.
fn advised(e: &kokofeed_http::NetError) -> String {
    e.advice()
        .map(str::to_owned)
        .unwrap_or_else(|| e.to_string())
}

#[cfg(test)]
mod problem_line_tests {
    use super::{ProblemKind, ProblemLine};

    #[test]
    fn a_success_clears_the_line_it_belongs_to() {
        let mut line = ProblemLine::default();
        line.raise(ProblemKind::Profile, "could not reach the server: reset");
        line.toggle();
        assert_eq!(line.words(), Some("could not reach the server: reset"));
        line.clear(ProblemKind::Profile);
        assert_eq!(line.words(), None);
        assert!(!line.is_open());
    }

    #[test]
    fn a_success_leaves_another_line_standing() {
        let mut line = ProblemLine::default();
        line.raise(ProblemKind::Publish, "could not reach the server: reset");
        line.clear(ProblemKind::Timeline);
        line.clear(ProblemKind::Profile);
        assert_eq!(line.words(), Some("could not reach the server: reset"));
    }

    #[test]
    fn a_new_failure_folds_the_detail_back_up() {
        let mut line = ProblemLine::default();
        line.raise(ProblemKind::Search, "first: detail");
        line.toggle();
        assert!(line.is_open());
        line.raise(ProblemKind::Search, "second: detail");
        assert!(!line.is_open());
        assert_eq!(line.words(), Some("second: detail"));
    }

    #[test]
    fn a_line_is_about_the_kind_that_raised_it() {
        let mut line = ProblemLine::default();
        assert!(!line.about(ProblemKind::Timeline));
        line.raise(ProblemKind::Timeline, "could not reach the server: reset");
        assert!(line.about(ProblemKind::Timeline));
        assert!(!line.about(ProblemKind::Profile));
        line.clear(ProblemKind::Timeline);
        assert!(!line.about(ProblemKind::Timeline));
    }

    #[test]
    fn a_failure_before_the_window_has_a_line_of_its_own() {
        let mut line = ProblemLine::at_start(Some("the keystore did not answer".to_owned()));
        assert_eq!(line.words(), Some("the keystore did not answer"));
        line.clear(ProblemKind::SignIn);
        assert_eq!(line.words(), Some("the keystore did not answer"));
        line.clear(ProblemKind::Startup);
        assert_eq!(line.words(), None);
    }
}

#[cfg(test)]
mod account_switch_tests {
    use super::*;

    fn page() -> SearchPage {
        SearchPage {
            people: Vec::new(),
            posts: Vec::new(),
            hashtags: Vec::new(),
            cursor: None,
        }
    }

    #[test]
    fn a_search_page_is_drawn_only_while_the_field_holds_its_query() {
        let found = page();
        // The query that produced the page: the page shows.
        assert!(shown_page("ana", "ana", Some(&found)).is_some());
        assert!(shown_page("  ana  ", "ana", Some(&found)).is_some());
        // Emptying the field is not searching, so the timeline shows again. This is the defect
        // that made the home timeline disappear for the rest of a session after one search.
        assert!(shown_page("", "ana", Some(&found)).is_none());
        assert!(shown_page("   ", "ana", Some(&found)).is_none());
        // A new query never inherits the previous answer.
        assert!(shown_page("koko", "ana", Some(&found)).is_none());
        // No page yet, whatever the field holds.
        assert!(shown_page("ana", "ana", None).is_none());
        assert!(shown_page("", "", None).is_none());
    }
}

#[cfg(test)]
mod profile_tab_tests {
    use super::*;

    fn who() -> RemoteId {
        RemoteId("01KOKOPROFILE".to_owned())
    }

    fn asked_about(feed: &FeedKind) -> Option<RemoteId> {
        match feed {
            FeedKind::Profile { id, .. } => Some(id.clone()),
            _ => None,
        }
    }

    fn view_of(feed: &FeedKind) -> Option<ProfileView> {
        match feed {
            FeedKind::Profile { view, .. } => Some(*view),
            _ => None,
        }
    }

    #[test]
    fn each_profile_tab_asks_for_its_own_feed() {
        let posts = profile_feed(&who(), ProfileView::Posts);
        let replies = profile_feed(&who(), ProfileView::Replies);
        let media = profile_feed(&who(), ProfileView::Media);
        assert_ne!(
            posts, replies,
            "the replies tab asked for the posts tab's feed"
        );
        assert_ne!(posts, media, "the media tab asked for the posts tab's feed");
        assert_ne!(
            replies, media,
            "the media tab asked for the replies tab's feed"
        );
        // The three differ by the tab alone. A feed that changed who was asked about would make
        // the test above pass while the window showed a different person's posts.
        for feed in [&posts, &replies, &media] {
            assert_eq!(
                asked_about(feed),
                Some(who()),
                "the tab changed who the window asked about"
            );
        }
        assert_eq!(view_of(&posts), Some(ProfileView::Posts));
        assert_eq!(view_of(&replies), Some(ProfileView::Replies));
        assert_eq!(view_of(&media), Some(ProfileView::Media));
    }

    #[test]
    fn a_press_on_the_tab_already_showing_asks_for_nothing() {
        for view in PROFILE_TABS {
            assert_eq!(
                tab_press(view, view),
                None,
                "{} asked the server again for the list already on screen",
                tab_label(view)
            );
        }
    }

    #[test]
    fn a_press_on_another_tab_asks_for_that_tab() {
        for current in PROFILE_TABS {
            for pressed in PROFILE_TABS {
                let asked = tab_press(current, pressed);
                if current == pressed {
                    assert!(asked.is_none(), "{} asked for itself", tab_label(current));
                } else {
                    assert_eq!(
                        asked,
                        Some(pressed),
                        "{} did not switch to {}",
                        tab_label(current),
                        tab_label(pressed)
                    );
                }
            }
        }
    }

    #[test]
    fn the_tabs_are_three_different_words() {
        let labels: Vec<&str> = PROFILE_TABS.iter().map(|view| tab_label(*view)).collect();
        assert_eq!(
            labels,
            vec!["Posts", "Replies", "Media"],
            "the strip reads in this order"
        );
        let mut unique = labels.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 3, "two tabs carry the same word: {labels:?}");
    }

    #[test]
    fn an_empty_tab_says_what_it_was_looking_for() {
        for view in PROFILE_TABS {
            let sentence = empty_tab(view);
            assert!(
                sentence
                    .to_lowercase()
                    .contains(&tab_label(view).to_lowercase()),
                "{sentence} does not name the {} tab",
                tab_label(view)
            );
        }
        let mut sentences: Vec<&str> = PROFILE_TABS.iter().map(|view| empty_tab(*view)).collect();
        sentences.sort_unstable();
        sentences.dedup();
        assert_eq!(sentences.len(), 3, "two tabs say the same thing is missing");
    }
}

#[cfg(test)]
mod reply_tests {
    use super::*;
    use kokofeed_model::{
        Counts, Network, PostViewer, Profile, ProfileViewer, RemoteId, Timestamp, Visibility,
    };

    fn who(handle: &str, name: Option<&str>) -> Profile {
        Profile {
            network: Network::Mastodon,
            remote_id: RemoteId("1".to_owned()),
            handle: handle.to_owned(),
            display_name: name.map(|n| n.to_owned()),
            avatar_url: None,
            banner_url: None,
            bio: None,
            followers: None,
            following: None,
            posts: None,
            is_bot: false,
            viewer: ProfileViewer::default(),
            labels: Vec::new(),
        }
    }

    fn post(id: &str) -> Post {
        Post {
            network: Network::Mastodon,
            id: RemoteId(id.to_owned()),
            cid: None,
            url: None,
            author: who("ana", Some("Ana")),
            created_at: Timestamp(0),
            edited_at: None,
            text: RichText::from_plain(id),
            languages: Vec::new(),
            content_warning: None,
            media: Vec::new(),
            card: None,
            poll: None,
            quote: None,
            reply: None,
            boosted_by: None,
            visibility: Visibility::Public,
            counts: Counts::default(),
            viewer: PostViewer::default(),
            labels: Vec::new(),
        }
    }

    fn reply_to(post: Post, text: &str) -> ReplyDraft {
        ReplyDraft {
            account: AccountId("koko".to_owned()),
            post,
            text: text.to_owned(),
            sending: false,
        }
    }

    #[test]
    fn a_reply_names_the_post_it_answers() {
        let target = post("01TARGET");
        let out = reply_outgoing(&reply_to(target.clone(), "  yes, that is the point  "), 7);
        assert!(out.is_some(), "a reply with text is something to send");
        let Some(out) = out else {
            return;
        };
        assert_eq!(
            out.reply_to.as_ref().map(|p| p.id.clone()),
            Some(target.id.clone()),
            "the reply did not name the post it answers, so it would go out as a post of its own"
        );
        assert_eq!(
            out.reply_to.as_ref().map(|p| p.network),
            Some(target.network),
            "the reply named a post on another network"
        );
        assert_eq!(out.text, "yes, that is the point", "the text is trimmed");
        assert!(
            out.content_warning.is_none(),
            "a reply carries no content warning of its own"
        );
    }

    #[test]
    fn a_reply_with_nothing_typed_is_not_sent() {
        for blank in ["", "   ", "\n\t "] {
            let out = reply_outgoing(&reply_to(post("01TARGET"), blank), 1);
            assert!(
                out.is_none(),
                "a blank reply was made into a post: {blank:?}"
            );
        }
    }

    #[test]
    fn a_post_on_its_own_answers_nothing() {
        let out = post_outgoing("  on its own  ", 3);
        assert!(out.is_some(), "a post with text is something to send");
        let Some(out) = out else {
            return;
        };
        assert!(out.reply_to.is_none(), "a post of its own answered a post");
        assert_eq!(out.text, "on its own");
        assert!(post_outgoing("  ", 3).is_none(), "a blank post was sent");
    }

    #[test]
    fn a_retried_reply_cannot_be_answered_with_the_post_before_it() {
        let reply = reply_to(post("01TARGET"), "same words");
        let answered = reply_outgoing(&reply, 42);
        let alone = post_outgoing("same words", 42);
        assert!(
            answered.is_some() && alone.is_some(),
            "both sends should be built"
        );
        let (Some(answered), Some(alone)) = (answered, alone) else {
            return;
        };
        assert_ne!(
            answered.idempotency_key, alone.idempotency_key,
            "a reply and a post sent in the same instant shared a retry key, so a retried reply \
             could be answered with the post before it"
        );
    }

    #[test]
    fn the_box_says_who_is_being_answered() {
        assert_eq!(reply_prompt(&post("01TARGET")), "Replying to Ana");
        let mut bare = post("01TARGET");
        bare.author = who("ana", None);
        assert_eq!(
            reply_prompt(&bare),
            "Replying to ana",
            "an account with no display name is named by its handle"
        );
    }
}

#[cfg(test)]
mod thread_catch_up_tests {
    use super::*;
    use kokofeed_model::{
        Counts, Network, PostViewer, Profile, ProfileViewer, RemoteId, RichText, Timestamp,
        Visibility,
    };

    fn post(id: &str) -> Post {
        Post {
            network: Network::Mastodon,
            id: RemoteId(id.to_owned()),
            cid: None,
            url: None,
            author: Profile {
                network: Network::Mastodon,
                remote_id: RemoteId("1".to_owned()),
                handle: "koko".to_owned(),
                display_name: None,
                avatar_url: None,
                banner_url: None,
                bio: None,
                followers: None,
                following: None,
                posts: None,
                is_bot: false,
                viewer: ProfileViewer::default(),
                labels: Vec::new(),
            },
            created_at: Timestamp(0),
            edited_at: None,
            text: RichText::from_plain(id),
            languages: Vec::new(),
            content_warning: None,
            media: Vec::new(),
            card: None,
            poll: None,
            quote: None,
            reply: None,
            boosted_by: None,
            visibility: Visibility::Public,
            counts: Counts::default(),
            viewer: PostViewer::default(),
            labels: Vec::new(),
        }
    }

    fn shown(id: &str) -> (u8, ThreadNode) {
        (
            0,
            ThreadNode::Post {
                post: Box::new(post(id)),
            },
        )
    }

    #[test]
    fn a_thread_is_checked_for_the_reply_that_just_went_out() {
        let flat = vec![shown("01ROOT"), shown("01OTHER")];
        assert!(
            thread_shows(&flat, &RemoteId("01OTHER".to_owned())),
            "a post that is in the thread was reported missing"
        );
        assert!(
            !thread_shows(&flat, &RemoteId("01NEW".to_owned())),
            "a reply that the thread does not hold was reported as shown, so the window would \
             stay quiet about a thread that is missing it"
        );
        // A gap where a post used to be is not the reply, and neither is an empty thread.
        let with_gap = vec![shown("01ROOT"), (1, ThreadNode::Deleted)];
        assert!(!thread_shows(&with_gap, &RemoteId("01NEW".to_owned())));
        assert!(!thread_shows(&[], &RemoteId("01NEW".to_owned())));
    }

    #[test]
    fn one_re_ask_is_owed_and_then_the_window_says_so() {
        let sent = |reasked| SentReply {
            id: RemoteId("01NEW".to_owned()),
            reasked,
        };
        // Nothing outstanding: a thread answer is only a thread answer.
        assert_eq!(catch_up(None, false), CatchUp::Nothing);
        assert_eq!(catch_up(None, true), CatchUp::Nothing);
        // The first answer already holds the reply, so nothing more is asked.
        assert_eq!(catch_up(Some(&sent(false)), true), CatchUp::Nothing);
        // It does not, so the one re-ask is still owed and the window says nothing yet.
        assert_eq!(catch_up(Some(&sent(false)), false), CatchUp::AskAgain);
        // After the re-ask, a thread that still does not hold it gets the sentence, and no third
        // ask: the window says what is true instead of polling the server.
        assert_eq!(catch_up(Some(&sent(true)), false), CatchUp::SayIt);
        assert_eq!(catch_up(Some(&sent(true)), true), CatchUp::Nothing);
    }

    #[test]
    fn the_sentence_says_the_reply_went_out() {
        assert!(
            REPLY_NOT_IN_THREAD.contains("went out"),
            "the sentence has to say the reply left: {REPLY_NOT_IN_THREAD}"
        );
        assert!(
            REPLY_NOT_IN_THREAD.contains("open the post again"),
            "the sentence has to say what to do: {REPLY_NOT_IN_THREAD}"
        );
    }
}

#[cfg(test)]
mod notification_line_tests {
    use super::*;
    use kokofeed_model::{Network, ProfileViewer, RemoteId};

    fn person(handle: &str, name: Option<&str>) -> Profile {
        Profile {
            network: Network::Mastodon,
            remote_id: RemoteId("1".to_owned()),
            handle: handle.to_owned(),
            display_name: name.map(|n| n.to_owned()),
            avatar_url: None,
            banner_url: None,
            bio: None,
            followers: None,
            following: None,
            posts: None,
            is_bot: false,
            viewer: ProfileViewer::default(),
            labels: Vec::new(),
        }
    }

    fn every_kind() -> [NotificationKind; 11] {
        [
            NotificationKind::Mention,
            NotificationKind::Reply,
            NotificationKind::Quote,
            NotificationKind::Like,
            NotificationKind::Boost,
            NotificationKind::Follow,
            NotificationKind::FollowRequest,
            NotificationKind::Poll,
            NotificationKind::PostUpdate,
            NotificationKind::NewPost,
            NotificationKind::Other,
        ]
    }

    #[test]
    fn every_kind_has_its_own_words() {
        let actor = person("ana", Some("Ana"));
        let lines: Vec<String> = every_kind()
            .iter()
            .map(|kind| notification_line(*kind, Some(&actor)))
            .collect();
        let mut unique = lines.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(),
            every_kind().len(),
            "two kinds read the same, so a person cannot tell them apart: {lines:?}"
        );
        // Every kind that is about a person names that person. A poll has no actor.
        for (kind, line) in every_kind().iter().zip(lines.iter()) {
            if *kind == NotificationKind::Poll {
                continue;
            }
            assert!(
                line.contains("Ana"),
                "{kind:?} reads {line:?} and does not say who did it"
            );
        }
    }

    #[test]
    fn an_account_with_no_display_name_is_named_by_its_handle() {
        assert_eq!(
            notification_line(NotificationKind::Like, Some(&person("ana", None))),
            "ana liked your post"
        );
    }

    #[test]
    fn a_notification_with_no_actor_still_reads() {
        assert_eq!(
            notification_line(NotificationKind::Follow, None),
            "Someone followed you"
        );
    }
}

#[cfg(test)]
mod liked_by_tests {
    use super::*;
    use kokofeed_model::{
        Counts, Network, PostViewer, Profile, ProfileViewer, RemoteId, RichText, Timestamp,
        Visibility,
    };

    fn post_with_likes(likes: u64) -> Post {
        Post {
            network: Network::Mastodon,
            id: RemoteId("01POST".to_owned()),
            cid: None,
            url: None,
            author: Profile {
                network: Network::Mastodon,
                remote_id: RemoteId("1".to_owned()),
                handle: "koko".to_owned(),
                display_name: None,
                avatar_url: None,
                banner_url: None,
                bio: None,
                followers: None,
                following: None,
                posts: None,
                is_bot: false,
                viewer: ProfileViewer::default(),
                labels: Vec::new(),
            },
            created_at: Timestamp(0),
            edited_at: None,
            text: RichText::from_plain("a post"),
            languages: Vec::new(),
            content_warning: None,
            media: Vec::new(),
            card: None,
            poll: None,
            quote: None,
            reply: None,
            boosted_by: None,
            visibility: Visibility::Public,
            counts: Counts {
                likes,
                ..Counts::default()
            },
            viewer: PostViewer::default(),
            labels: Vec::new(),
        }
    }

    #[test]
    fn the_heading_says_the_number_the_post_already_showed() {
        assert_eq!(liked_heading(&post_with_likes(1)), "Liked by 1 person");
        assert_eq!(liked_heading(&post_with_likes(2)), "Liked by 2 people");
        assert_eq!(liked_heading(&post_with_likes(0)), "Liked by 0 people");
    }

    #[test]
    fn a_post_with_no_likes_offers_no_list() {
        assert!(
            !offers_liked_by(&post_with_likes(0)),
            "a post with nobody behind it offered a list of who liked it"
        );
        assert!(offers_liked_by(&post_with_likes(1)));
        assert!(offers_liked_by(&post_with_likes(9)));
    }
}

#[cfg(test)]
mod relation_control_tests {
    use super::*;

    fn viewer(following: bool, muted: bool, blocked: bool, blocked_by: bool) -> ProfileViewer {
        ProfileViewer {
            following,
            requested: false,
            followed_by: false,
            muted,
            blocked,
            blocked_by,
        }
    }

    #[test]
    fn muting_and_blocking_each_draw_their_own_words() {
        let plain = viewer(false, false, false, false);
        assert_eq!(mute_choice(&plain), ("mute", Relation::Mute, false));
        assert_eq!(block_choice(&plain), ("block", Relation::Block, false));
        let done = viewer(false, true, true, false);
        assert_eq!(done.muted && done.blocked, true);
        assert_eq!(mute_choice(&done), ("unmute", Relation::Unmute, true));
        assert_eq!(block_choice(&done), ("unblock", Relation::Unblock, true));
        // The words differ between the two controls, so a press can never be read as the other.
        assert_ne!(mute_choice(&plain).0, block_choice(&plain).0);
        assert_ne!(mute_choice(&done).0, block_choice(&done).0);
    }

    #[test]
    fn a_pressed_control_is_the_one_that_undoes_it() {
        // Each state pairs its label with the action that reverses it, in both directions.
        let on = viewer(true, true, true, true);
        assert_eq!(mute_choice(&on).1, Relation::Unmute);
        assert_eq!(block_choice(&on).1, Relation::Unblock);
        let off = viewer(false, false, false, false);
        assert_eq!(mute_choice(&off).1, Relation::Mute);
        assert_eq!(block_choice(&off).1, Relation::Block);
    }

    #[test]
    fn a_block_is_never_silent_in_either_direction() {
        assert!(block_note(&viewer(false, false, false, false)).is_none());
        let mine = block_note(&viewer(false, false, true, false));
        assert!(
            mine.is_some_and(|n| n.contains("You have blocked")),
            "a block the person made says nothing: {mine:?}"
        );
        let theirs = block_note(&viewer(false, false, false, true));
        assert!(
            theirs.is_some_and(|n| n.contains("has blocked you")),
            "a block against the person says nothing: {theirs:?}"
        );
        assert_ne!(mine, theirs, "the two directions read the same");
    }

    #[test]
    fn a_mute_is_a_pressed_control_and_not_a_sentence() {
        // Muting is lighter than blocking and needs no sentence of its own: the pressed control
        // says it. The two must not both speak.
        let muted = viewer(false, true, false, false);
        assert!(block_note(&muted).is_none());
        assert!(mute_choice(&muted).2);
    }
}
