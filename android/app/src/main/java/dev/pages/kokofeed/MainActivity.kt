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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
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

private const val BLUESKY_CLIENT_ID = "https://kokofeed.pages.dev/oauth/client-metadata-android.json"
private const val REDIRECT = "dev.pages.kokofeed:/oauth/callback"

/**
 * The one sentence the screen shows for a failure, in the same voice as the invite-code lines.
 * The core writes in plain words, so the sentence is the part before the first colon; everything
 * after it, and anything unexpected, goes to the log where the detail belongs.
 */
private fun plainProblem(raw: String): String {
    Log.w("kokofeed", "problem: $raw")
    val text = raw.removePrefix("reason=").trim()
    return when {
        text.startsWith("could not reach the server") -> "Could not reach that server. Check the address, or try again in a moment."
        text.startsWith("that server address is not allowed") -> "That address points at a private network, so the app will not connect to it."
        text.startsWith("that address is not a valid web address") -> "That does not look like a web address."
        text.startsWith("the server took too long") -> "That server took too long to answer. Try again."
        text.startsWith("the server redirected") -> "That server redirected somewhere this app will not follow."
        text.startsWith("the server is rate limiting") -> text.replaceFirstChar { it.uppercase() }
        text.isEmpty() -> "Something went wrong. The log has the detail."
        else -> text.substringBefore(": ").replaceFirstChar { it.uppercase() }
    }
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

class MainActivity : ComponentActivity() {
    private var callback by mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        callback = intent?.dataString
        val tlsProblem = Tls.start(applicationContext)
        val app = Kokofeed(AndroidSecrets(applicationContext), BLUESKY_CLIENT_ID, REDIRECT)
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

    @Composable
    private fun Root(app: Kokofeed, returned: String?, tlsProblem: String?, consumed: () -> Unit) {
        val context = LocalContext.current
        var appearance by remember { mutableStateOf(loadAppearance(context)) }
        val scope = rememberCoroutineScope()
        val items = remember { mutableStateListOf<Item>() }
        var cursors by remember { mutableStateOf("") }
        var accounts by remember { mutableStateOf(JSONArray(app.accounts())) }
        var waiting by remember { mutableStateOf<String?>(null) }
        var error by remember { mutableStateOf(tlsProblem) }
        var input by remember { mutableStateOf("") }
        var draft by remember { mutableStateOf("") }
        var mastodon by remember { mutableStateOf(false) }

        suspend fun load(more: Boolean) {
            val home = JSONObject(app.home(if (more) cursors else ""))
            val fresh = home.getJSONArray("items")
            if (!more) items.clear()
            for (i in 0 until fresh.length()) {
                val row = fresh.getJSONObject(i)
                items.add(Item(row.getString("account"), row.getJSONObject("post")))
            }
            cursors = home.getJSONObject("cursors").toString()
            val failures = home.getJSONArray("failures")
            if (failures.length() > 0) error = plainProblem(failures.getJSONObject(0).getString("message"))
        }

        fun guarded(block: suspend () -> Unit) {
            // Off the main thread: the certificate check talks to Java, and a network call there
            // is refused by the platform.
            scope.launch(Dispatchers.IO) {
                try {
                    block()
                } catch (e: Exception) {
                    error = plainProblem(e.message ?: e.toString())
                }
            }
        }

        LaunchedEffect(accounts.length()) {
            if (accounts.length() > 0) guarded { load(false) }
        }

        LaunchedEffect(returned) {
            val url = returned ?: return@LaunchedEffect
            val which = waiting ?: return@LaunchedEffect
            consumed()
            guarded {
                if (which == "bluesky") app.finishBluesky(url) else app.finishMastodon(url)
                accounts = JSONArray(app.accounts())
                waiting = null
                input = ""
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
            AppearanceRow(appearance) { next ->
                appearance = next
                saveAppearance(context, next)
            }
            error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            if (accounts.length() == 0) {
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
                        guarded {
                            val url = if (mastodon) app.beginMastodon(input.trim()) else app.beginBluesky(input.trim())
                            waiting = if (mastodon) "mastodon" else "bluesky"
                            openBrowser(url)
                        }
                    },
                ) { Text(if (waiting == null) "Continue" else "Waiting for your browser...") }
                Text(
                    "You approve access on your own server in the browser. Kokofeed never sees your password.",
                    style = MaterialTheme.typography.bodySmall,
                )
            } else {
                val first = accounts.getJSONObject(0).getString("id")
                OutlinedTextField(
                    value = draft,
                    onValueChange = { draft = it },
                    modifier = Modifier.fillMaxWidth(),
                    label = { Text("What's happening?") },
                )
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        enabled = draft.isNotBlank(),
                        onClick = {
                            guarded {
                                app.publish(first, draft.trim(), "", "")
                                draft = ""
                                load(false)
                            }
                        },
                    ) { Text("Post") }
                    TextButton(onClick = { guarded { load(false) } }) { Text("Refresh") }
                    TextButton(onClick = {
                        for (i in 0 until accounts.length()) app.removeAccount(accounts.getJSONObject(i).getString("id"))
                        accounts = JSONArray(app.accounts())
                        items.clear()
                    }) { Text("Sign out") }
                }
                LazyColumn(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    itemsIndexed(items) { index, item ->
                        Column {
                            Text("${item.author}  @${item.handle}", style = MaterialTheme.typography.labelMedium)
                            Text(item.warning?.let { "CW: $it" } ?: item.text)
                            Row {
                                TextButton(onClick = {
                                    guarded { act(app, items, index, if (item.boosted) "unboost" else "boost") }
                                }) { Text("boost ${item.boosts}" + if (item.boosted) " *" else "") }
                                TextButton(onClick = {
                                    guarded { act(app, items, index, if (item.liked) "unlike" else "like") }
                                }) { Text("like ${item.likes}" + if (item.liked) " *" else "") }
                            }
                        }
                    }
                    item {
                        if (cursors != "{}" && cursors.isNotEmpty()) {
                            TextButton(onClick = { guarded { load(true) } }) { Text("Older posts") }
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
    private fun AppearanceRow(appearance: Appearance, onPick: (Appearance) -> Unit) {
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
        }
    }

    private suspend fun act(app: Kokofeed, items: MutableList<Item>, index: Int, action: String) {
        val item = items[index]
        val updated = app.interact(item.account, item.post.toString(), action)
        items[index] = Item(item.account, JSONObject(updated))
    }
}
