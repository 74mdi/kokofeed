package dev.pages.kokofeed

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.Surface
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import org.json.JSONArray
import org.json.JSONObject
import uniffi.kokofeed_ffi.Kokofeed
import uniffi.kokofeed_ffi.postPlainText
import uniffi.kokofeed_ffi.redactedForLog

private const val BLUESKY_CLIENT_ID = "https://kokofeed.pages.dev/oauth/client-metadata-android.json"
private const val REDIRECT = "dev.pages.kokofeed:/oauth/callback"

/**
 * The one sentence the screen shows for a failure, in the same voice as the invite-code lines.
 * The core writes in plain words, so the sentence is the part before the first colon; everything
 * after it, and anything unexpected, goes to the log where the detail belongs.
 */
private fun plainDetail(raw: String): String? {
    val text = raw.removePrefix("reason=").trim()
    // The sentence is the part before the first colon; what follows it is the reason, which is
    // what a person who runs the server needs and what the log already keeps.
    val tail = text.substringAfter(": ", "")
    return tail.ifEmpty { null }
}

private fun plainProblem(raw: String, where: String): String {
    Log.w("kokofeed", "problem: $where: ${redactedForLog(raw)}")
    return adviceSentence(raw)
}

/**
 * The sentence for a failure, without the log call, so a test can hold every branch to its own
 * words. Decision 057: a branch that never fires is invisible when a plausible fallback prints
 * something close, so each branch is tested for something only it produces.
 */
internal fun adviceSentence(raw: String): String {
    val text = raw.removePrefix("reason=").trim()
    // The core writes these sentences with a capital, and the checks below are in lower case, so
    // matching on the text as it arrives never fired: every failure fell through to the last line,
    // which happens to print the same words for a certificate refusal and so hid it.
    val lower = text.lowercase()
    return when {
        lower.startsWith("could not reach the server") -> "Could not reach that server. Check the address, or try again in a moment."
        lower.startsWith("that server address is not allowed") -> "That address points at a private network, so the app will not connect to it."
        lower.startsWith("that server's certificate was refused") -> "That server's certificate was refused. If you run that server yourself, check its certificate; otherwise there is nothing to retry."
        lower.startsWith("that address is not a valid web address") -> "That does not look like a web address."
        lower.startsWith("the server took too long") -> "That server took too long to answer. Try again."
        lower.startsWith("the server redirected") -> "That server redirected somewhere this app will not follow."
        lower.startsWith("the server is rate limiting") -> text.replaceFirstChar { it.uppercase() }
        text.isEmpty() -> "Something went wrong. The log has the detail."
        else -> text.substringBefore(": ").replaceFirstChar { it.uppercase() }
    }
}

/**
 * The account the screen acts as: the saved choice while that account is still held, the first
 * one held otherwise. One rule for the whole screen, so a removal can never leave it with nothing
 * to act as.
 */
internal fun pickActive(ids: List<String>, saved: String?): String? =
    ids.firstOrNull { it == saved } ?: ids.firstOrNull()

/**
 * Whether the screen draws the search answer: only while the field still holds the query that
 * produced it. Emptying the field is not searching, so the timeline shows again, and a new query
 * never inherits the previous answer.
 */
internal fun showsSearchPage(search: String, resultsFor: String): Boolean {
    val query = search.trim()
    return query.isNotEmpty() && query == resultsFor.trim()
}

/** The ids the account list holds, in the order the core returned them. */
internal fun idsOf(accounts: JSONArray): List<String> =
    (0 until accounts.length()).map { accounts.getJSONObject(it).getString("id") }

/** The handle for an account id, or null when that account is not held. */
internal fun handleOf(accounts: JSONArray, id: String?): String? {
    if (id == null) return null
    for (i in 0 until accounts.length()) {
        val row = accounts.getJSONObject(i)
        if (row.getString("id") == id) return row.getString("handle")
    }
    return null
}

/** One signed-in account's post, kept as the JSON the core gave us so we can hand it back. */
private class Item(val account: String, var post: JSONObject) {
    val text: String get() = postPlainText(post.toString())
    val author: String
        get() = post.getJSONObject("author").let { it.optString("display_name").ifEmpty { it.getString("handle") } }
    val handle: String get() = post.getJSONObject("author").getString("handle")
    val liked: Boolean get() = post.getJSONObject("viewer").getBoolean("liked")
    val boosted: Boolean get() = post.getJSONObject("viewer").getBoolean("boosted")
    val likes: Long get() = post.getJSONObject("counts").getLong("likes")
    val boosts: Long get() = post.getJSONObject("counts").getLong("boosts")
    val warning: String? get() = post.optJSONObject("content_warning")?.getString("text")
}

/**
 * Which network the person started signing in to. It lives outside the activity because the
 * browser opens in this task and the callback comes back as a new activity, so anything held
 * inside one instance is gone by the time the code arrives.
 */
private object PendingSignIn {
    var which: String? = null
}

/**
 * One core for the whole process. The pending sign-in lives inside it, so a second activity
 * (the one the browser callback creates) has to reach the same instance or the code arrives at a
 * core that never started a sign-in.
 */
private object Core {
    private var app: Kokofeed? = null

    fun get(context: android.content.Context): Kokofeed =
        app ?: Kokofeed.withTrust(
            AndroidSecrets(context.applicationContext),
            BLUESKY_CLIENT_ID,
            REDIRECT,
            // The certificates a person accepted for one server, in this app's own config directory.
            // Nothing exports it and nothing backs it up: a decision made on one phone is not a
            // decision made on another.
            java.io.File(context.applicationContext.filesDir, "trusted-certificates.jsonl").absolutePath,
        )
            .also { app = it }
}

class MainActivity : ComponentActivity() {
    private var callback by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        callback = intent?.dataString
        val tlsProblem = Tls.start(applicationContext)
        val app = Core.get(applicationContext)
        setContent {
            Root(app, callback, tlsProblem) { callback = null }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        callback = intent.dataString
    }

    private fun openBrowser(url: String) {
        CustomTabsIntent.Builder().build().launchUrl(this, Uri.parse(url))
    }

    @OptIn(ExperimentalLayoutApi::class)
    @Composable
    private fun Root(app: Kokofeed, returned: String?, tlsProblem: String?, consumed: () -> Unit) {
        val context = LocalContext.current
        var appearance by remember { mutableStateOf(loadAppearance(context)) }
        val scope = rememberCoroutineScope()
        val items = remember { mutableStateListOf<Item>() }
        var cursor by remember { mutableStateOf("") }
        var accounts by remember { mutableStateOf(JSONArray(app.accounts())) }
        var active by remember { mutableStateOf(pickActive(idsOf(accounts), appearance.active)) }
        // Text typed under an account and not posted yet, kept per account so a switch never
        // carries a draft across and switching back returns it.
        val drafts = remember { mutableStateMapOf<String, String>() }
        var confirmRemove by remember { mutableStateOf<String?>(null) }
        // True while the sign-in form is open beside an account that is already signed in. Without
        // it the form only exists when there are no accounts at all, so a second account could be
        // added only by removing the first one.
        var adding by remember { mutableStateOf(false) }
        // The theme tokens take the top of a phone screen, which put the composer and its Post
        // button below the fold: the app opened looking like a theme editor. On a phone the panel
        // now sits behind a control that is itself in the first screenful, and it opens at full
        // size rather than as a squeezed strip. A window wide enough to hold the panel beside the
        // content keeps it visible, because the reason to fold it is space.
        var appearanceOpen by remember { mutableStateOf(false) }
        val wide = LocalConfiguration.current.screenWidthDp >= 600
        var search by remember { mutableStateOf("") }
        var results by remember { mutableStateOf<JSONObject?>(null) }
        var resultsFor by remember { mutableStateOf("") }
        var searching by remember { mutableStateOf(false) }
        var waiting by remember { mutableStateOf(PendingSignIn.which) }
        var error by remember { mutableStateOf(tlsProblem) }
        // The platform's own words for a failure, shown under the sentence. Decision 056 asks for
        // them: a person told the refusal and its reason can act, one told only a summary cannot.
        var errorDetail by remember { mutableStateOf<String?>(null) }
        // True while the last failure was the server's certificate. The refusal then governs the
        // screen rather than sitting above it: a composer that invites a post to a server the app
        // has just refused to talk to is the same defect as a button that cannot work.
        var refused by remember { mutableStateOf(false) }
        // The certificate the platform refused, in the words the core can show: subject, issuer,
        // dates and the print in groups of four. Empty when nothing has been refused.
        var refusedCert by remember { mutableStateOf("") }
        // The certificates this app holds, and the host whose removal is waiting to be confirmed.
        // A stored decision can only be undone from here, so the list is part of the feature rather
        // than a settings extra.
        var trusted by remember { mutableStateOf("[]") }
        var confirmForget by remember { mutableStateOf<String?>(null) }
        var input by remember { mutableStateOf("") }
        var draft by remember { mutableStateOf("") }
        var mastodon by remember { mutableStateOf(false) }
        // Which core this screen is running, asked once. A stale library under fresh UI is the one
        // thing a build reuses without saying so; the appearance panel is where the app's own
        // facts live, so that is where this one is said.
        val coreId = remember { runCatching { app.coreBuildId() }.getOrDefault("unknown") }

        suspend fun load(more: Boolean) {
            val id = active ?: return
            val page = JSONObject(app.feed(id, "{\"kind\":\"home\"}", if (more && cursor.isNotEmpty()) cursor else null))
            val fresh = page.getJSONArray("posts")
            if (!more) items.clear()
            for (i in 0 until fresh.length()) items.add(Item(id, fresh.getJSONObject(i)))
            cursor = if (page.isNull("next_cursor")) "" else page.getString("next_cursor")
            // A page that arrived is the refusal being over, so the screen stops saying it is.
            refused = false
            refusedCert = ""
            error = null
            errorDetail = null
        }

        fun guarded(where: String = "request", block: suspend () -> Unit) {
            // Off the main thread: the certificate check talks to Java, and a network call there
            // is refused by the platform.
            scope.launch(Dispatchers.IO) {
                try {
                    block()
                } catch (e: Exception) {
                    val raw = e.message ?: e.toString()
                    error = plainProblem(raw, where)
                    errorDetail = plainDetail(raw)
                    refused = raw.removePrefix("reason=").trim().lowercase()
                        .startsWith("that server's certificate was refused")
                    refusedCert = if (refused) app.lastRefused() else ""
                }
            }
        }

        fun choose(id: String) {
            if (id == active) return
            val current = active
            if (current != null) {
                if (draft.isBlank()) drafts.remove(current) else drafts[current] = draft
            }
            draft = drafts.remove(id) ?: ""
            active = id
            appearance = appearance.copy(active = id)
            saveAppearance(context, appearance)
            items.clear()
            cursor = ""
            search = ""
            results = null
            resultsFor = ""
            confirmRemove = null
        }

        fun removeAccount(id: String) {
            guarded("remove account") {
                app.removeAccount(id)
                accounts = JSONArray(app.accounts())
                drafts.remove(id)
                val next = pickActive(idsOf(accounts), appearance.active.takeIf { it != id })
                active = next
                appearance = appearance.copy(active = next)
                saveAppearance(context, appearance)
                confirmRemove = null
                items.clear()
                cursor = ""
                if (next == null) {
                    search = ""
                    results = null
                    resultsFor = ""
                }
            }
        }

        fun runSearch() {
            val id = active ?: return
            val query = search.trim()
            if (query.isEmpty()) return
            searching = true
            error = null
            errorDetail = null
            guarded("search") {
                try {
                    results = JSONObject(app.search(id, query, null))
                    resultsFor = query
                } finally {
                    searching = false
                }
            }
        }

        // The stored certificates are read when the screen first draws and whenever the account
        // list changes, so the list is there before anyone presses anything.
        LaunchedEffect(accounts.length()) {
            trusted = app.trustedCertificates()
        }

        LaunchedEffect(active, accounts.length()) {
            if (active != null) guarded("timeline") { load(false) }
        }

        LaunchedEffect(returned) {
            val url = returned ?: return@LaunchedEffect
            val which = waiting
            consumed()
            if (which == null) {
                // The link arrived after the app lost track of the sign-in it belongs to. Say so,
                // because a browser that comes back to an unchanged screen looks like nothing
                // happened at all.
                error = "That sign-in link arrived after the app had forgotten it. Start again."
                errorDetail = null
                return@LaunchedEffect
            }
            guarded("sign-in") {
                if (which == "bluesky") app.finishBluesky(url) else app.finishMastodon(url)
                accounts = JSONArray(app.accounts())
                active = pickActive(idsOf(accounts), appearance.active)
                waiting = null
                PendingSignIn.which = null
                input = ""
                adding = false
            }
        }

        MaterialTheme(
            colorScheme = scheme(appearance),
            shapes = shapes(appearance),
            typography = typography(
                if (appearance.font == "mono") PAPER_MONO else null,
                LINES[appearance.lines] ?: 1.5f,
            ),
        ) {
        val base = LocalDensity.current
        val picked = if (appearance.scale > 0f) appearance.scale else 1f
        val spacing = DENSITIES[appearance.density] ?: 1f
        CompositionLocalProvider(
            LocalDensity provides Density(
                density = base.density * spacing,
                fontScale = base.fontScale * picked,
            ),
        ) {
        Surface(
            modifier = Modifier.fillMaxSize(),
            color = MaterialTheme.colorScheme.background,
        ) {
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text("Kokofeed", style = MaterialTheme.typography.titleMedium)
            if (wide || appearanceOpen) {
                AppearanceRow(appearance, coreId) { next ->
                    appearance = next
                    saveAppearance(context, next)
                }
                if (!wide) {
                    TextButton(onClick = { appearanceOpen = false }) { Text("Hide appearance") }
                }
            } else {
                TextButton(onClick = { appearanceOpen = true }) { Text("Appearance") }
            }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            // The reason in the platform's words, smaller and quieter than the sentence: it is for
            // the person who runs the server, and it is what makes the refusal checkable.
            errorDetail?.let {
                Text(it, style = MaterialTheme.typography.bodySmall)
            }
            // The certificate itself, before any button: a person deciding whether to trust a
            // server has to see what it presented, and the print is what they compare.
            if (refused && refusedCert.isNotEmpty()) {
                val cert = remember(refusedCert) { JSONObject(refusedCert) }
                Column(modifier = Modifier.fillMaxWidth()) {
                    Text(
                        "Certificate for " + cert.optString("host"),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Text("Subject: " + cert.optString("subject"), style = MaterialTheme.typography.bodySmall)
                    Text("Issuer: " + cert.optString("issuer"), style = MaterialTheme.typography.bodySmall)
                    Text(
                        "Valid " + cert.optString("not_before") + " to " + cert.optString("not_after"),
                        style = MaterialTheme.typography.bodySmall,
                    )
                    Text(cert.optString("grouped"), style = MaterialTheme.typography.bodySmall)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Button(
                            onClick = {
                                guarded("trust") {
                                    app.trustLastRefused()
                                    refusedCert = ""
                                    refused = false
                                    error = null
                                    errorDetail = null
                                    trusted = app.trustedCertificates()
                                    load(false)
                                }
                            },
                        ) { Text("Trust this certificate") }
                        TextButton(onClick = { refusedCert = "" }) { Text("Cancel") }
                    }
                }
            }
            if (accounts.length() == 0 || adding) {
                Text("Sign in", style = MaterialTheme.typography.titleLarge)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TextButton(onClick = { mastodon = false }) { Text(if (!mastodon) "Bluesky *" else "Bluesky") }
                    TextButton(onClick = { mastodon = true }) { Text(if (mastodon) "Mastodon *" else "Mastodon") }
                }
                OutlinedTextField(
                    value = input,
                    onValueChange = { input = it },
                    modifier = Modifier.fillMaxWidth(),
                    label = { Text(if (mastodon) "mastodon.social" else "alice.bsky.social") },
                    singleLine = true,
                )
                Button(
                    enabled = input.isNotBlank() && waiting == null && tlsProblem == null,
                    onClick = {
                        error = null
                        errorDetail = null
                        guarded("sign-in") {
                            val url = if (mastodon) app.beginMastodon(input.trim()) else app.beginBluesky(input.trim())
                            waiting = if (mastodon) "mastodon" else "bluesky"
                            PendingSignIn.which = waiting
                            openBrowser(url)
                        }
                    },
                ) { Text(if (waiting == null) "Continue" else "Waiting for your browser...") }
                Text(
                    "You approve access on your own server in the browser. Kokofeed never sees your password.",
                    style = MaterialTheme.typography.bodySmall,
                )
                if (adding) {
                    TextButton(onClick = { adding = false; error = null; errorDetail = null }) { Text("Cancel") }
                }
            }
            if (accounts.length() > 0) {
                // A handle carries its server, so one account is about 195dp wide with its remove
                // control beside it. Two of them are wider than a 720 pixel phone, and in a row that
                // scrolled sideways the second account and its x sat past the right edge where a
                // person could not see them. Wrapping puts every account on screen, and each
                // account's label and its remove control stay together on one line.
                FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    for (i in 0 until accounts.length()) {
                        val row = accounts.getJSONObject(i)
                        val id = row.getString("id")
                        val handle = row.getString("handle")
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            // The label chooses the account and does nothing else. Removal has its
                            // own control beside it, and it asks first: a press meant to use an
                            // account must never drop its sign-in.
                            TextButton(onClick = { choose(id) }) {
                                Text(
                                    if (id == active) "@$handle *" else "@$handle",
                                    style = MaterialTheme.typography.labelMedium,
                                )
                            }
                            TextButton(onClick = { confirmRemove = id }) {
                                Text("x", style = MaterialTheme.typography.labelSmall)
                            }
                        }
                    }
                }
                if (!adding) {
                    TextButton(onClick = { adding = true; error = null; errorDetail = null }) { Text("Add account") }
                }
                // The certificates a person accepted for one server each. The host and the print,
                // not the port: the match is the host and the certificate, and a port on screen
                // would say the trust is scoped to one when it is not.
                run {
                    val stored = runCatching { JSONArray(trusted) }.getOrNull()
                    if (stored != null && stored.length() > 0) {
                        Text(
                            "This device trusts these certificates for their own server:",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        for (i in 0 until stored.length()) {
                            val entry = stored.getJSONObject(i)
                            val host = entry.optString("host")
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Column(modifier = Modifier.fillMaxWidth(0.7f)) {
                                    Text(host, style = MaterialTheme.typography.bodySmall)
                                    Text(entry.optString("grouped"), style = MaterialTheme.typography.labelSmall)
                                }
                                TextButton(onClick = { confirmForget = host }) { Text("Forget") }
                            }
                        }
                    }
                }
                confirmForget?.let { host ->
                    Column {
                        Text(
                            "Forget the certificate for $host? The next refresh will refuse that server again, until you trust it.",
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Button(
                                onClick = {
                                    guarded("forget") {
                                        app.forgetCertificate(host)
                                        trusted = app.trustedCertificates()
                                        confirmForget = null
                                    }
                                },
                            ) { Text("Forget") }
                            TextButton(onClick = { confirmForget = null }) { Text("Keep") }
                        }
                    }
                }
                confirmRemove?.let { id ->
                    val handle = handleOf(accounts, id)
                    if (handle != null) {
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("Remove @$handle from this app?", style = MaterialTheme.typography.bodySmall)
                            Button(onClick = { removeAccount(id) }) { Text("Remove") }
                            TextButton(onClick = { confirmRemove = null }) { Text("Keep") }
                        }
                    }
                }
                OutlinedTextField(
                    value = draft,
                    onValueChange = { draft = it },
                    enabled = !refused,
                    modifier = Modifier.fillMaxWidth(),
                    label = { Text("What's happening?") },
                )
                Text(
                    if (refused) {
                        // The reason is in the banner above; this line only says what it means here.
                        "Posting is paused until the connection to this server works."
                    } else {
                        "Posting as " + (handleOf(accounts, active)?.let { "@$it" } ?: "no account")
                    },
                    style = MaterialTheme.typography.bodySmall,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        enabled = draft.isNotBlank() && active != null && !refused,
                        onClick = {
                            val id = active ?: return@Button
                            guarded("post") {
                                app.publish(id, draft.trim(), "", "")
                                draft = ""
                                drafts.remove(id)
                                load(false)
                            }
                        },
                    ) { Text("Post") }
                    TextButton(onClick = { guarded("timeline") { load(false) } }) { Text("Refresh") }
                }
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    OutlinedTextField(
                        value = search,
                        onValueChange = { search = it },
                        modifier = Modifier.weight(1f),
                        label = { Text("Search people and posts") },
                        singleLine = true,
                    )
                    Button(
                        enabled = search.isNotBlank() && !searching && active != null,
                        onClick = { runSearch() },
                    ) { Text(if (searching) "Searching..." else "Search") }
                }
                // A plain column, not a LazyColumn: this whole screen is inside a vertically
                // scrolling column, and a lazy list there has no height to measure against.
                if (showsSearchPage(search, resultsFor)) {
                    val page = results
                    if (page == null) {
                        Text("Nothing found for that.", style = MaterialTheme.typography.bodySmall)
                    } else {
                        val people = page.optJSONArray("people") ?: JSONArray()
                        if (people.length() > 0) Text("People", style = MaterialTheme.typography.labelMedium)
                        for (i in 0 until people.length()) {
                            val person = people.getJSONObject(i)
                            val name = person.optString("display_name").ifEmpty { person.getString("handle") }
                            Text("$name  @${person.getString("handle")}", style = MaterialTheme.typography.bodySmall)
                        }
                        val posts = page.optJSONArray("posts") ?: JSONArray()
                        if (posts.length() > 0) Text("Posts", style = MaterialTheme.typography.labelMedium)
                        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            for (i in 0 until posts.length()) {
                                val item = Item(active ?: "", posts.getJSONObject(i))
                                postRow(item) { action ->
                                    guarded {
                                        val updated = JSONObject(app.interact(item.account, item.post.toString(), action))
                                        posts.put(i, updated)
                                        results = JSONObject(page.toString())
                                    }
                                }
                            }
                            if (people.length() == 0 && posts.length() == 0) {
                                Text("Nothing found for that.", style = MaterialTheme.typography.bodySmall)
                            }
                        }
                    }
                } else {
                    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        items.forEachIndexed { index, item ->
                            postRow(item) { action ->
                                guarded("action") { act(app, items, index, action) }
                            }
                        }
                        if (cursor.isNotEmpty()) {
                            TextButton(onClick = { guarded("timeline") { load(true) } }) { Text("Older posts") }
                        }
                    }
                }
            }
        }
        }
        }
        }
    }

    @Composable
    private fun AppearanceRow(appearance: Appearance, coreId: String, onPick: (Appearance) -> Unit) {
        val small = MaterialTheme.typography.labelSmall
        Column(verticalArrangement = Arrangement.spacedBy(0.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                for (key in PRESETS.keys) {
                    TextButton(onClick = { onPick(appearance.copy(theme = key)) }) {
                        Text(if (appearance.theme == key) "$key *" else key, style = small)
                    }
                }
            }
            Row(
                horizontalArrangement = Arrangement.spacedBy(2.dp),
                modifier = Modifier.horizontalScroll(rememberScrollState()),
            ) {
                TextButton(onClick = { onPick(appearance.copy(accent = null)) }) {
                    Text(if (appearance.accent == null) "theme *" else "theme", style = small)
                }
                for (hex in ACCENTS.values) {
                    val chosen = appearance.accent == hex
                    TextButton(onClick = { onPick(appearance.copy(accent = hex)) }) {
                        Box(
                            Modifier
                                .size(16.dp)
                                .clip(CircleShape)
                                .background(parseHex(hex) ?: Color.Gray)
                                .border(
                                    width = if (chosen) 2.dp else 1.dp,
                                    color = MaterialTheme.colorScheme.onBackground,
                                    shape = CircleShape,
                                ),
                        )
                    }
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                for (key in SHAPES.keys) {
                    TextButton(onClick = { onPick(appearance.copy(shape = key)) }) {
                        Text(if (appearance.shape == key) "$key *" else key, style = small)
                    }
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                for ((name, value) in SCALES) {
                    TextButton(onClick = { onPick(appearance.copy(scale = value)) }) {
                        Text(if (appearance.scale == value) "$name *" else name, style = small)
                    }
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                for (key in FONTS) {
                    TextButton(onClick = { onPick(appearance.copy(font = key)) }) {
                        Text(if (appearance.font == key) "$key *" else key, style = small)
                    }
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                for (key in LINES.keys) {
                    TextButton(onClick = { onPick(appearance.copy(lines = key)) }) {
                        Text(if (appearance.lines == key) "$key *" else key, style = small)
                    }
                }
            }
            Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
                for (key in DENSITIES.keys) {
                    TextButton(onClick = { onPick(appearance.copy(density = key)) }) {
                        Text(if (appearance.density == key) "$key *" else key, style = small)
                    }
                }
            }
            Text(
                "core $coreId",
                style = small,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    @Composable
    private fun postRow(item: Item, onAct: (String) -> Unit) {
        Column {
            Text("${item.author}  @${item.handle}", style = MaterialTheme.typography.labelMedium)
            Text(item.warning?.let { "CW: $it" } ?: item.text)
            Row {
                TextButton(onClick = { onAct(if (item.boosted) "unboost" else "boost") }) {
                    Text("boost ${item.boosts}" + if (item.boosted) " *" else "")
                }
                TextButton(onClick = { onAct(if (item.liked) "unlike" else "like") }) {
                    Text("like ${item.likes}" + if (item.liked) " *" else "")
                }
            }
        }
    }

    private suspend fun act(app: Kokofeed, items: MutableList<Item>, index: Int, action: String) {
        val item = items[index]
        val updated = app.interact(item.account, item.post.toString(), action)
        items[index] = Item(item.account, JSONObject(updated))
    }
}
