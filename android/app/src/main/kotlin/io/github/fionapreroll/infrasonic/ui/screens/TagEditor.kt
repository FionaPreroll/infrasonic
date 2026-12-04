// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)

package io.github.fionapreroll.infrasonic.ui.screens

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.navigation.NavHostController
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.LocalTagChange
import io.github.fionapreroll.infrasonic.core.LocalTagEdit
import io.github.fionapreroll.infrasonic.core.LocalTags
import io.github.fionapreroll.infrasonic.core.MbRelease
import io.github.fionapreroll.infrasonic.core.LocalWriteReport
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.ui.components.ErrorBox
import io.github.fionapreroll.infrasonic.ui.components.SectionTitle
import io.github.fionapreroll.infrasonic.ui.components.errorText
import io.github.fionapreroll.infrasonic.ui.toast
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream

/** The songs the tag editor opens with; see [editTags]. */
private object TagSelection {
    var ids: List<String> = emptyList()
}

/** Open the tag editor for local songs, in the order they are listed. */
fun NavHostController.editTags(ids: List<String>) {
    if (ids.isEmpty()) return
    TagSelection.ids = ids
    navigate(Routes.TAG_EDITOR)
}

fun emptyEdit() = LocalTagEdit(null, null, null, null, null, null, null, null, null, null, null, null, null)

/** The text fields of the editor, with how they read and change [LocalTags] and [LocalTagEdit]. */
private enum class TagField(val label: Int, val number: Boolean = false) {
    Title(R.string.tag_title),
    Artist(R.string.tag_artist),
    Album(R.string.tag_album),
    AlbumArtist(R.string.tag_album_artist),
    Track(R.string.tag_track, number = true),
    TrackTotal(R.string.tag_of, number = true),
    Disc(R.string.tag_disc, number = true),
    DiscTotal(R.string.tag_of, number = true),
    Year(R.string.tag_year, number = true),
    Genre(R.string.tag_genre),
    Comment(R.string.tag_comment),
    ;

    fun of(t: LocalTags): String = when (this) {
        Title -> t.title
        Artist -> t.artist
        Album -> t.album
        AlbumArtist -> t.albumArtist
        Track -> t.track?.toString()
        TrackTotal -> t.trackTotal?.toString()
        Disc -> t.disc?.toString()
        DiscTotal -> t.discTotal?.toString()
        Year -> t.year?.toString()
        Genre -> t.genre
        Comment -> t.comment
    }.orEmpty()

    /** [e] with this field set to [value]; an empty value removes the tag. */
    fun set(e: LocalTagEdit, value: String): LocalTagEdit {
        val n = value.trim().toUIntOrNull() ?: 0u
        return when (this) {
            Title -> e.copy(title = value.trim())
            Artist -> e.copy(artist = value.trim())
            Album -> e.copy(album = value.trim())
            AlbumArtist -> e.copy(albumArtist = value.trim())
            Track -> e.copy(track = n)
            TrackTotal -> e.copy(trackTotal = n)
            Disc -> e.copy(disc = n)
            DiscTotal -> e.copy(discTotal = n)
            Year -> e.copy(year = n.toInt())
            Genre -> e.copy(genre = value.trim())
            Comment -> e.copy(comment = value.trim())
        }
    }
}

/** What happens to the cover. */
private sealed interface CoverChange {
    data object Keep : CoverChange
    data object Remove : CoverChange
    class Set(val data: ByteArray) : CoverChange
}

@Composable
fun TagEditorScreen() {
    val ids = rememberSaveable { TagSelection.ids }
    val tags by produceState<Result<List<LocalTags>>?>(null, ids) { value = runCatching { Graph.core.localTags(ids) } }
    val r = tags
    when {
        r == null -> Screen(stringResource(R.string.tags_edit)) { CircularProgressIndicator(Modifier.padding(24.dp)) }
        r.isFailure -> Screen(stringResource(R.string.tags_edit)) { ErrorBox(errorText(r.exceptionOrNull()!!)) }
        else -> Editor(r.getOrThrow())
    }
}

@Composable
private fun Editor(songs: List<LocalTags>) {
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    // A field the songs share shows their value; one they differ in shows "(different)" and stays as it is until typed in.
    val values = remember { mutableStateMapOf<TagField, String>().apply { TagField.entries.forEach { f -> put(f, songs.map(f::of).distinct().singleOrNull().orEmpty()) } } }
    val mixed = remember { TagField.entries.filter { f -> songs.map(f::of).distinct().size > 1 }.toSet() }
    val touched = remember { mutableStateMapOf<TagField, Boolean>() }
    var compilation by remember { mutableStateOf(songs.map { it.compilation }.distinct().singleOrNull()) }
    var compilationTouched by remember { mutableStateOf(false) }
    var cover by remember { mutableStateOf<CoverChange>(CoverChange.Keep) }
    // Values per song, from the file names or the numbering.
    val perSong = remember { mutableStateMapOf<String, LocalTagEdit>() }
    var patternOpen by remember { mutableStateOf(false) }
    var musicBrainzOpen by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    val write = rememberTagWriter { nav.popBackStack() }

    fun changes(): List<LocalTagChange> = songs.map { s ->
        var e = perSong[s.id] ?: emptyEdit()
        TagField.entries.filter { touched[it] == true }.forEach { f -> e = f.set(e, values[f].orEmpty()) }
        if (compilationTouched) e = e.copy(compilation = compilation == true)
        when (val c = cover) {
            CoverChange.Keep -> {}
            CoverChange.Remove -> e = e.copy(cover = ByteArray(0))
            is CoverChange.Set -> e = e.copy(cover = c.data)
        }
        LocalTagChange(s.id, e)
    }.filter { it.edit != emptyEdit() }

    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) {
            scope.launch {
                val data = withContext(Dispatchers.IO) { coverBytes(context, uri) }
                if (data == null) context.toast(R.string.tags_cover_bad) else cover = CoverChange.Set(data)
            }
        }
    }
    val title = if (songs.size == 1) songs[0].name else pluralStringResource(R.plurals.tags_editing, songs.size, songs.size)
    Screen(title, actions = {
        IconButton(onClick = {
            val c = changes()
            if (c.isEmpty()) context.toast(R.string.tags_nothing_changed) else write(c)
        }, modifier = Modifier.testTag("tags-save")) { Icon(Icons.Default.Check, stringResource(R.string.save)) }
        IconButton(onClick = { menu = true }) { Icon(Icons.Default.MoreVert, stringResource(R.string.more)) }
        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
            DropdownMenuItem(text = { Text(stringResource(R.string.tags_from_names)) }, onClick = { menu = false; patternOpen = true })
            DropdownMenuItem(text = { Text(stringResource(R.string.tags_musicbrainz)) }, onClick = { menu = false; musicBrainzOpen = true })
            if (songs.size > 1) {
                DropdownMenuItem(text = { Text(stringResource(R.string.tags_number)) }, onClick = {
                    menu = false
                    songs.forEachIndexed { i, s ->
                        perSong[s.id] = (perSong[s.id] ?: emptyEdit()).copy(track = (i + 1).toUInt(), trackTotal = songs.size.toUInt())
                    }
                    touched.remove(TagField.Track)
                    touched.remove(TagField.TrackTotal)
                })
            }
        }
    }) {
        Column(
            Modifier.verticalScroll(rememberScrollState()).padding(16.dp).imePadding(),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            @Composable
            fun field(f: TagField, modifier: Modifier = Modifier.fillMaxWidth()) {
                OutlinedTextField(
                    values[f].orEmpty(),
                    { values[f] = it; touched[f] = true },
                    modifier.testTag("tag-${f.name}"),
                    label = { Text(stringResource(f.label)) },
                    placeholder = stringResource(R.string.tags_mixed).takeIf { f in mixed && touched[f] != true }?.let { { Text(it) } },
                    singleLine = f != TagField.Comment,
                    keyboardOptions = if (f.number) KeyboardOptions(keyboardType = KeyboardType.Number) else KeyboardOptions.Default,
                )
            }
            field(TagField.Title)
            field(TagField.Artist)
            field(TagField.Album)
            field(TagField.AlbumArtist)
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                field(TagField.Track, Modifier.weight(1f))
                field(TagField.TrackTotal, Modifier.weight(1f))
                field(TagField.Disc, Modifier.weight(1f))
                field(TagField.DiscTotal, Modifier.weight(1f))
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                field(TagField.Year, Modifier.weight(1f))
                field(TagField.Genre, Modifier.weight(2f))
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(compilation == true, { compilation = it; compilationTouched = true })
                Text(
                    stringResource(R.string.tag_compilation) + if (compilation == null && !compilationTouched) " " + stringResource(R.string.tags_mixed) else "",
                )
            }
            field(TagField.Comment)
            SectionTitle(stringResource(R.string.tag_cover))
            Text(
                stringResource(
                    when (cover) {
                        CoverChange.Keep -> R.string.tags_cover_kept
                        CoverChange.Remove -> R.string.tags_cover_removed
                        is CoverChange.Set -> R.string.tags_cover_new
                    },
                ),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }) {
                    Text(stringResource(R.string.tags_cover_pick))
                }
                OutlinedButton(onClick = {
                    scope.launch {
                        val data = runCatching {
                            val album = Graph.core.song(songs[0].id).albumId ?: error("no album")
                            Graph.core.coverArt(album, null)
                        }.getOrNull()
                        if (data == null) context.toast(R.string.tags_cover_bad) else cover = CoverChange.Set(data)
                    }
                }) { Text(stringResource(R.string.tags_cover_folder)) }
                OutlinedButton(onClick = { cover = CoverChange.Remove }) { Text(stringResource(R.string.tags_cover_remove)) }
            }
            if (perSong.isNotEmpty()) {
                SectionTitle(stringResource(R.string.tags_changes))
                songs.forEach { s -> perSong[s.id]?.let { e -> Text("${s.name}: ${summary(e)}", style = MaterialTheme.typography.bodySmall) } }
            }
        }
    }
    if (patternOpen) {
        PatternDialog(songs, onDismiss = { patternOpen = false }) { found ->
            found.forEach { c ->
                val old = perSong[c.id] ?: emptyEdit()
                val n = c.edit
                perSong[c.id] = old.copy(
                    title = n.title ?: old.title,
                    artist = n.artist ?: old.artist,
                    album = n.album ?: old.album,
                    track = n.track ?: old.track,
                    disc = n.disc ?: old.disc,
                    year = n.year ?: old.year,
                )
            }
            patternOpen = false
        }
    }
    if (musicBrainzOpen) {
        MusicBrainzDialog(songs, onDismiss = { musicBrainzOpen = false }) { found, picture ->
            // The release's values per song; fields typed in still win.
            found.forEach { c -> perSong[c.id] = c.edit }
            picture?.let { cover = CoverChange.Set(it) }
            musicBrainzOpen = false
        }
    }
}

/** Looks the album of [songs] up on MusicBrainz by artist and name; the release chosen gives [onApply] its values. */
@Composable
private fun MusicBrainzDialog(songs: List<LocalTags>, onDismiss: () -> Unit, onApply: (List<LocalTagChange>, ByteArray?) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var artist by remember { mutableStateOf(songs.map { it.albumArtist ?: it.artist }.distinct().singleOrNull().orEmpty()) }
    var album by remember { mutableStateOf(songs.map { it.album }.distinct().singleOrNull().orEmpty()) }
    var withCover by remember { mutableStateOf(true) }
    var found by remember { mutableStateOf<List<MbRelease>?>(null) }
    var busy by remember { mutableStateOf(false) }
    fun search() {
        busy = true
        scope.launch {
            found = runCatching { Graph.core.musicbrainzSearch(artist, album) }.onFailure { context.toast(it) }.getOrNull()
            busy = false
        }
    }
    fun choose(release: MbRelease) {
        busy = true
        scope.launch {
            runCatching {
                val tags = Graph.core.musicbrainzTags(release.id, songs.map { it.id })
                val picture = if (withCover && tags.changes.isNotEmpty()) runCatching { Graph.core.musicbrainzCover(release.id) }.getOrNull() else null
                tags to picture
            }.onSuccess { (tags, picture) ->
                if (tags.changes.isEmpty()) {
                    context.toast(R.string.tags_musicbrainz_no_match)
                } else {
                    val n = tags.unmatched.size
                    if (n > 0) context.toast(context.resources.getQuantityString(R.plurals.tags_musicbrainz_unmatched, n, n))
                    onApply(tags.changes, picture)
                }
            }.onFailure { context.toast(it) }
            busy = false
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.tags_musicbrainz)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(artist, { artist = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.tag_artist)) }, singleLine = true)
                OutlinedTextField(album, { album = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.tag_album)) }, singleLine = true)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(withCover, { withCover = it })
                    Text(stringResource(R.string.tags_musicbrainz_cover))
                }
                if (busy) CircularProgressIndicator(Modifier.size(32.dp))
                found?.let { list ->
                    if (list.isEmpty()) Text(stringResource(R.string.tags_musicbrainz_none))
                    list.forEach { r ->
                        val tracks = pluralStringResource(R.plurals.tags_musicbrainz_tracks, r.tracks.toInt(), r.tracks.toInt())
                        Column(Modifier.fillMaxWidth().clickable(enabled = !busy) { choose(r) }.padding(vertical = 6.dp)) {
                            Text("${r.title} · ${r.artist}")
                            Text(
                                listOfNotNull(r.date, r.country, r.format, tracks).joinToString(" · "),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                Text(stringResource(R.string.tags_musicbrainz_hint), style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = { TextButton(enabled = !busy && album.isNotBlank(), onClick = ::search) { Text(stringResource(R.string.search)) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** A change in a line: `3 · Ada Sine · Waves · First Wave`. */
@Composable
private fun summary(e: LocalTagEdit): String {
    val cover = e.cover?.let { if (it.isEmpty()) stringResource(R.string.tags_cover_removed) else stringResource(R.string.tags_cover_new) }
    return listOfNotNull(e.track?.toString(), e.artist, e.album, e.title, e.year?.toString(), e.genre, cover)
        .filter { it.isNotEmpty() }.joinToString(" · ")
}

private val PATTERN_FIELDS = listOf("%track%", "%title%", "%artist%", "%album%", "%disc%", "%year%", "%_%")

@Composable
private fun PatternDialog(songs: List<LocalTags>, onDismiss: () -> Unit, onApply: (List<LocalTagChange>) -> Unit) {
    val ids = remember(songs) { songs.map { it.id } }
    var pattern by remember { mutableStateOf(Graph.core.localNamePattern(ids)) }
    val found = remember(pattern) { Graph.core.localFromNames(pattern, ids) }
    val names = remember(songs) { songs.associate { it.id to it.name } }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.tags_from_names)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(pattern, { pattern = it }, Modifier.fillMaxWidth(), label = { Text(stringResource(R.string.tags_pattern)) }, singleLine = true)
                Text(stringResource(R.string.tags_pattern_hint), style = MaterialTheme.typography.bodySmall)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    PATTERN_FIELDS.forEach { f -> AssistChip(onClick = { pattern += f }, label = { Text(f) }) }
                }
                if (found.isEmpty()) {
                    Text(stringResource(R.string.tags_pattern_none), color = MaterialTheme.colorScheme.error)
                }
                found.take(8).forEach { c ->
                    Text("${names[c.id]}\n→ ${summary(c.edit)}", style = MaterialTheme.typography.bodySmall)
                }
            }
        },
        confirmButton = { TextButton(enabled = found.isNotEmpty(), onClick = { onApply(found) }) { Text(stringResource(R.string.tags_apply)) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** "Save filled-in tags": shows what the library filled in for [ids] and writes it into the files. */
@Composable
fun FillInDialog(ids: List<String>, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val changes = remember(ids) { Graph.core.localFilledIn(ids) }
    val write = rememberTagWriter(onDismiss)
    var saving by remember { mutableStateOf(false) }
    val names by produceState<Map<String, String>>(emptyMap(), ids) {
        value = runCatching { Graph.core.localTags(changes.map { it.id }).associate { it.id to it.name } }.getOrDefault(emptyMap())
    }
    if (changes.isEmpty()) {
        LaunchedEffect(Unit) {
            context.toast(R.string.tags_fill_in_none)
            onDismiss()
        }
        return
    }
    if (saving) return
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.tags_fill_in)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(stringResource(R.string.tags_fill_in_hint))
                changes.forEach { c -> Text("${names[c.id].orEmpty()}\n→ ${summary(c.edit)}", style = MaterialTheme.typography.bodySmall) }
            }
        },
        confirmButton = { TextButton(onClick = { saving = true; write(changes) }) { Text(stringResource(R.string.save)) } },
        dismissButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/**
 * Writes changes of tags: asks Android first for the media store's files (Android 11 and later), then shows what was
 * written and what not, with Undo. [onDone] runs when that is closed.
 */
@Composable
fun rememberTagWriter(onDone: () -> Unit): (List<LocalTagChange>) -> Unit {
    val context = LocalContext.current
    var pending by remember { mutableStateOf<List<LocalTagChange>?>(null) }
    var report by remember { mutableStateOf<LocalWriteReport?>(null) }
    var writing by remember { mutableStateOf(false) }
    fun write(changes: List<LocalTagChange>) {
        writing = true
        // Not the screen's scope: leaving it must not stop a write halfway through the songs.
        Graph.scope.launch {
            report = runCatching { Graph.core.localWriteTags(changes) }.getOrElse { e ->
                context.toast(e)
                null
            }
            writing = false
            Graph.local.edited()
            if (report == null) onDone()
        }
    }
    val allow = rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { r ->
        val p = pending
        pending = null
        if (r.resultCode == Activity.RESULT_OK && p != null) write(p)
    }
    if (writing) {
        AlertDialog(onDismissRequest = {}, confirmButton = {}, text = { CircularProgressIndicator(Modifier.size(32.dp)) })
    }
    report?.let { rep ->
        AlertDialog(
            onDismissRequest = { report = null; onDone() },
            title = { Text(pluralStringResource(R.plurals.tags_saved, rep.written.toInt(), rep.written.toInt())) },
            text = {
                if (rep.failed.isNotEmpty()) {
                    Column(Modifier.verticalScroll(rememberScrollState())) {
                        Text(stringResource(R.string.tags_failed))
                        rep.failed.forEach { f -> Text("${f.name}: ${f.reason}", style = MaterialTheme.typography.bodySmall) }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { report = null; onDone() }) { Text(stringResource(R.string.ok)) } },
            dismissButton = {
                if (rep.written > 0u) {
                    TextButton(onClick = {
                        report = null
                        Graph.scope.launch {
                            runCatching { Graph.core.localUndo() }.onFailure { context.toast(it) }
                            Graph.local.edited()
                        }
                        onDone()
                    }) { Text(stringResource(R.string.tags_undo)) }
                }
            },
        )
    }
    return { changes ->
        val media = Graph.core.localLocations(changes.map { it.id }).filter { it.startsWith("content://media/") }.map(Uri::parse)
        if (media.isNotEmpty() && Build.VERSION.SDK_INT >= 30) {
            pending = changes
            val request = MediaStore.createWriteRequest(context.contentResolver, media)
            allow.launch(IntentSenderRequest.Builder(request.intentSender).build())
        } else {
            // Before Android 11 the media store lets the app change only its own files: the others are in the report.
            write(changes)
        }
    }
}

/** A picture for the cover: JPEG or PNG as it is when small enough, anything else made a JPEG of at most 1200 pixels. */
private fun coverBytes(context: android.content.Context, uri: Uri): ByteArray? {
    val data = context.contentResolver.openInputStream(uri)?.use { input ->
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(64 shl 10)
        while (out.size() <= MAX_PICTURE) {
            val n = input.read(buffer)
            if (n < 0) break
            out.write(buffer, 0, n)
        }
        out.toByteArray()
    } ?: return null
    if (data.size > MAX_PICTURE) return null
    val jpeg = data.size > 2 && data[0] == 0xFF.toByte() && data[1] == 0xD8.toByte()
    val png = data.size > 8 && data[0] == 0x89.toByte() && data[1] == 'P'.code.toByte()
    if ((jpeg || png) && data.size <= 2 shl 20) return data
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(data, 0, data.size, bounds)
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / (sample * 2) >= 1200) sample *= 2
    val bmp = BitmapFactory.decodeByteArray(data, 0, data.size, BitmapFactory.Options().apply { inSampleSize = sample }) ?: return null
    val scale = 1200f / maxOf(bmp.width, bmp.height)
    val sized = if (scale < 1f) Bitmap.createScaledBitmap(bmp, (bmp.width * scale).toInt(), (bmp.height * scale).toInt(), true) else bmp
    return ByteArrayOutputStream().use { out ->
        sized.compress(Bitmap.CompressFormat.JPEG, 90, out)
        out.toByteArray()
    }
}

/** The largest picture read from the gallery: as large as a file may hold. */
private const val MAX_PICTURE = 16 shl 20

/** The menu of a local album or folder: edit the tags of its [songs], or save what the library filled in for them. */
@Composable
fun LocalTagsMenu(songs: suspend () -> List<String>) {
    if (LocalTv.current) return
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var open by remember { mutableStateOf(false) }
    var fillIn by remember { mutableStateOf<List<String>?>(null) }
    Box {
        IconButton(onClick = { open = true }) { Icon(Icons.Default.MoreVert, stringResource(R.string.more)) }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            DropdownMenuItem(text = { Text(stringResource(R.string.tags_edit)) }, onClick = {
                open = false
                scope.launch { runCatching { songs() }.onSuccess { nav.editTags(it) }.onFailure { context.toast(it) } }
            })
            DropdownMenuItem(text = { Text(stringResource(R.string.tags_fill_in)) }, onClick = {
                open = false
                scope.launch { runCatching { songs() }.onSuccess { fillIn = it }.onFailure { context.toast(it) } }
            })
        }
    }
    fillIn?.let { FillInDialog(it) { fillIn = null } }
}
