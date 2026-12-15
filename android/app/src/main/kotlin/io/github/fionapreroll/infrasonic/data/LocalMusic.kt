// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import android.Manifest
import android.content.ContentUris
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.MediaStore
import androidx.core.content.edit
import io.github.fionapreroll.infrasonic.core.Infrasonic
import io.github.fionapreroll.infrasonic.core.LocalEntry
import io.github.fionapreroll.infrasonic.core.LocalFileOpener
import io.github.fionapreroll.infrasonic.core.LocalScanProgress
import io.github.fionapreroll.infrasonic.core.LocalUnreadable
import io.github.fionapreroll.infrasonic.core.localFileWanted
import io.github.fionapreroll.infrasonic.core.logMessage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject

/** A folder of the library: a document tree the user picked, or [LocalMusic.DEVICE] for all music on the device. */
data class LocalRoot(val id: String, val name: String)

/** A folder whose music stays out of the library, by its [fileKey] (`primary:Music/Signal`), and its name. */
data class ExcludedFolder(val key: String, val name: String)

/** A listed file and its [fileKey] or [deviceKey], when it has one. */
private class Listed(val key: String?, val entry: LocalEntry)

/**
 * The local music library: the folders the user chose, their scan, and how the Rust library opens their files.
 * The files come from document trees (the system's folder picker, so SD cards and USB drives too) or from the media
 * store ("all music on the device").
 */
class LocalMusic(private val context: Context, private val core: Infrasonic, private val scope: CoroutineScope) {
    private val sp = context.getSharedPreferences("library", Context.MODE_PRIVATE)

    private val _roots = MutableStateFlow(readRoots())
    val roots: StateFlow<List<LocalRoot>> = _roots.asStateFlow()

    private val _excluded = MutableStateFlow(readExcluded())
    val excluded: StateFlow<List<ExcludedFolder>> = _excluded.asStateFlow()

    private val _scanning = MutableStateFlow(false)

    /** The folders changed while a scan ran: scan again when it ends. */
    private var again = false
    val scanning: StateFlow<Boolean> = _scanning.asStateFlow()

    /** How many files the running scan has read of how many; null while it lists the folders. */
    private val _progress = MutableStateFlow<LocalScanProgress?>(null)
    val progress: StateFlow<LocalScanProgress?> = _progress.asStateFlow()

    /** Goes up whenever the library changed: pages that show it load again. */
    private val _version = MutableStateFlow(0)
    val version: StateFlow<Int> = _version.asStateFlow()

    private val _songs = MutableStateFlow(0)
    val songs: StateFlow<Int> = _songs.asStateFlow()

    /** The files whose tags could not be read (LOC-unreadable), by where they are. */
    private val _unreadable = MutableStateFlow<List<LocalUnreadable>>(emptyList())
    val unreadable: StateFlow<List<LocalUnreadable>> = _unreadable.asStateFlow()

    /** Library folders that could not be read at the last scan (permission taken back, card removed). */
    private val _unreachable = MutableStateFlow<Set<String>>(emptySet())
    val unreachable: StateFlow<Set<String>> = _unreachable.asStateFlow()

    private val opener = object : LocalFileOpener {
        override fun open(location: String) = open(location, "r")

        override fun openWrite(location: String) = open(location, "rw")

        private fun open(location: String, mode: String): Int = try {
            context.contentResolver.openFileDescriptor(Uri.parse(location), mode)?.detachFd() ?: -1
        } catch (e: Exception) {
            // Gone, or the permission was taken back (or never given, for writing to the media store's files):
            // the library says the song cannot be opened.
            logMessage("info", "cannot open a local file ($mode): ${e.javaClass.simpleName}")
            -1
        }
    }

    /** Load the library as it was, then look for changes. */
    fun start() {
        core.localSetOpener(opener)
        scope.launch {
            runCatching { core.localLoad() }.onSuccess {
                _songs.value = it.toInt()
                _unreadable.value = core.localUnreadable()
            }.onFailure { logMessage("warn", "cannot load the local library: ${it.message}") }
            changed()
            scan()
        }
    }

    /** The app changed the library (tags written): pages that show it load again. */
    fun edited() = changed()

    private fun changed() {
        _version.value++
        Graph.pages.stale()
    }

    /** Bring the library up to date with its folders. */
    fun scan() {
        if (_scanning.value) {
            again = true
            return
        }
        _scanning.value = true
        val watch = scope.launch {
            while (isActive) {
                _progress.value = core.localScanProgress().takeIf { it.total > 0u }
                delay(PROGRESS_MS)
            }
        }
        scope.launch {
            try {
                val roots = _roots.value
                val excluded = _excluded.value.map { it.key }
                val listed = withContext(Dispatchers.IO) {
                    // A file that two library folders list (a folder and one inside it, or a folder and all music on the
                    // device) belongs to the outer folder, and to all music on the device last.
                    val seen = HashSet<String>()
                    roots.sortedBy { if (it.id == DEVICE) Int.MAX_VALUE else treeKey(Uri.parse(it.id)).length }
                        .associate { r -> r.id to list(r, excluded)?.filter { it.key == null || seen.add(it.key) }?.map { it.entry } }
                }
                _unreachable.value = listed.filterValues { it == null }.keys
                // Folders that cannot be read keep their songs until they can again or are removed.
                val readable = listed.filterValues { it != null }
                val r = core.localScan(readable.keys.toList(), readable.values.flatMap { it.orEmpty() })
                _unreadable.value = core.localUnreadable()
                _songs.value = r.songs.toInt()
                if (r.added + r.updated + r.removed > 0u) logMessage("info", "local library: ${r.added} added, ${r.updated} updated, ${r.removed} removed")
            } catch (e: Exception) {
                logMessage("warn", "the scan of the local library failed: ${e.message}")
            } finally {
                watch.cancel()
                _progress.value = null
                _scanning.value = false
                changed()
                if (again) {
                    again = false
                    scan()
                }
            }
        }
    }

    /** Add a folder from the system's folder picker, keeping the permission to read (and later write) it. */
    fun addTree(tree: Uri) {
        val flags = Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION
        runCatching { context.contentResolver.takePersistableUriPermission(tree, flags) }
            .recoverCatching { context.contentResolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION) }
        val id = tree.toString()
        if (_roots.value.any { it.id == id }) return
        setRoots(_roots.value + LocalRoot(id, treeName(tree)))
        scan()
    }

    /** Leave a folder picked in the system's folder picker, and the folders inside it, out of the library. */
    fun exclude(tree: Uri) {
        val key = treeKey(tree)
        if (_excluded.value.any { it.key == key }) return
        setExcluded(_excluded.value + ExcludedFolder(key, treeName(tree)))
        scan()
    }

    /** Take an excluded folder back into the library. */
    fun include(key: String) {
        setExcluded(_excluded.value.filter { it.key != key })
        scan()
    }

    private fun setExcluded(folders: List<ExcludedFolder>) {
        _excluded.value = folders
        val a = JSONArray()
        folders.forEach { a.put(JSONObject().put("key", it.key).put("name", it.name)) }
        sp.edit { putString("excluded", a.toString()) }
    }

    private fun readExcluded(): List<ExcludedFolder> {
        val a = runCatching { JSONArray(sp.getString("excluded", "[]")) }.getOrNull() ?: return emptyList()
        return (0 until a.length()).mapNotNull { i ->
            a.optJSONObject(i)?.let { ExcludedFolder(it.optString("key"), it.optString("name")) }?.takeIf { it.key.isNotEmpty() }
        }
    }

    /** Whether the app may read the media store's music. */
    fun mayReadDevice(): Boolean = context.checkSelfPermission(DEVICE_PERMISSION) == PackageManager.PERMISSION_GRANTED

    /** Add or remove all music on the device; adding needs [DEVICE_PERMISSION]. */
    fun setDeviceMusic(on: Boolean) {
        if (on && _roots.value.none { it.id == DEVICE }) {
            setRoots(_roots.value + LocalRoot(DEVICE, ""))
            scan()
        } else if (!on) {
            remove(DEVICE)
        }
    }

    fun remove(id: String) {
        setRoots(_roots.value.filter { it.id != id })
        if (id != DEVICE) {
            runCatching { context.contentResolver.releasePersistableUriPermission(Uri.parse(id), Intent.FLAG_GRANT_READ_URI_PERMISSION) }
        }
        scope.launch {
            runCatching { core.localForget(id) }
            _songs.value = runCatching { core.localLoad().toInt() }.getOrDefault(_songs.value)
            changed()
        }
    }

    private fun setRoots(roots: List<LocalRoot>) {
        _roots.value = roots
        val a = JSONArray()
        roots.forEach { a.put(JSONObject().put("id", it.id).put("name", it.name)) }
        sp.edit { putString("roots", a.toString()) }
    }

    private fun readRoots(): List<LocalRoot> {
        val a = runCatching { JSONArray(sp.getString("roots", "[]")) }.getOrNull() ?: return emptyList()
        return (0 until a.length()).mapNotNull { i ->
            a.optJSONObject(i)?.let { LocalRoot(it.optString("id"), it.optString("name")) }?.takeIf { it.id.isNotEmpty() }
        }
    }

    private fun treeName(tree: Uri): String {
        val doc = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree))
        return runCatching {
            context.contentResolver.query(doc, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            }
        }.getOrNull() ?: tree.lastPathSegment?.substringAfterLast(':').orEmpty()
    }

    /** The music, covers and lyrics files of a library folder outside the [excluded] ones; null when it cannot be read. */
    private fun list(root: LocalRoot, excluded: List<String>): List<Listed>? = try {
        if (root.id == DEVICE) listDevice(excluded) else listTree(Uri.parse(root.id), excluded)
    } catch (e: Exception) {
        // A permission taken back, a card or drive removed.
        logMessage("info", "cannot list a library folder: ${e.javaClass.simpleName}")
        null
    }

    private fun listTree(tree: Uri, excluded: List<String>): List<Listed>? {
        val resolver = context.contentResolver
        val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED)
        val out = ArrayList<Listed>()
        val folders = ArrayDeque<Triple<String, String, Int>>()
        folders += Triple(DocumentsContract.getTreeDocumentId(tree), "", 0)
        var first = true
        while (folders.isNotEmpty() && out.size < MAX_FILES) {
            val (doc, path, depth) = folders.removeLast()
            val cursor = resolver.query(DocumentsContract.buildChildDocumentsUriUsingTree(tree, doc), columns, null, null, null)
            if (cursor == null && first) return null
            first = false
            cursor?.use { c ->
                while (c.moveToNext()) {
                    val name = c.getString(1) ?: continue
                    if (name.startsWith('.')) continue
                    val child = if (path.isEmpty()) name else "$path/$name"
                    val key = fileKey(tree.authority, c.getString(0))
                    if (isExcluded(key, excluded)) continue
                    if (c.getString(2) == Document.MIME_TYPE_DIR) {
                        if (depth < MAX_DEPTH) folders += Triple(c.getString(0), child, depth + 1)
                    } else if (localFileWanted(name)) {
                        val location = DocumentsContract.buildDocumentUriUsingTree(tree, c.getString(0))
                        out += Listed(key, LocalEntry(tree.toString(), child, location.toString(), c.getLong(3).coerceAtLeast(0).toULong(), c.getLong(4)))
                    }
                }
            }
        }
        return out
    }

    /** The media store's music; it lists no covers or lyrics files to an app that may only read audio. */
    private fun listDevice(excluded: List<String>): List<Listed>? {
        if (!mayReadDevice()) return null
        val media = MediaStore.Audio.Media.EXTERNAL_CONTENT_URI
        val q = Build.VERSION.SDK_INT >= 29
        val where = if (q) MediaStore.Audio.Media.RELATIVE_PATH else @Suppress("DEPRECATION") MediaStore.Audio.Media.DATA
        val volume = if (q) MediaStore.Audio.Media.VOLUME_NAME else MediaStore.Audio.Media._ID
        val columns = arrayOf(MediaStore.Audio.Media._ID, MediaStore.Audio.Media.DISPLAY_NAME, MediaStore.Audio.Media.SIZE, MediaStore.Audio.Media.DATE_MODIFIED, where, volume)
        val storage = Environment.getExternalStorageDirectory().path.trimEnd('/') + "/"
        val out = ArrayList<Listed>()
        context.contentResolver.query(media, columns, "${MediaStore.Audio.Media.IS_MUSIC} != 0", null, null)?.use { c ->
            while (c.moveToNext() && out.size < MAX_FILES) {
                val name = c.getString(1) ?: continue
                val place = c.getString(4) ?: continue
                val path = devicePath(q, place, name, storage)
                if (!localFileWanted(name) || path.split('/').any { it.startsWith('.') }) continue
                val key = if (q) deviceKey(c.getString(5).orEmpty(), path) else legacyDeviceKey(place, storage)
                if (key != null && isExcluded(key, excluded)) continue
                val location = ContentUris.withAppendedId(media, c.getLong(0))
                out += Listed(key, LocalEntry(DEVICE, path, location.toString(), c.getLong(2).coerceAtLeast(0).toULong(), c.getLong(3) * 1000))
            }
        } ?: return null
        return out
    }

    companion object {
        /** The id of the library folder "all music on the device". */
        const val DEVICE = "media"

        val DEVICE_PERMISSION = if (Build.VERSION.SDK_INT >= 33) Manifest.permission.READ_MEDIA_AUDIO else Manifest.permission.READ_EXTERNAL_STORAGE

        /** The most files listed per library folder, as many as the library takes. */
        private const val MAX_FILES = 200_000
        private const val MAX_DEPTH = 32
        private const val PROGRESS_MS = 500L
    }
}

/**
 * A song's path in "all music on the device": the media store's folder below the storage (Android 10 and later:
 * `Music/Album/`) and its name; before Android 10 the whole path, without the storage's when it is on it.
 */
internal fun devicePath(relative: Boolean, place: String, name: String, storage: String): String = when {
    relative -> place.trim('/').let { if (it.isEmpty()) name else "$it/$name" }
    place.startsWith(storage) -> place.removePrefix(storage)
    else -> place.trimStart('/')
}

/** The authority of the system's storage provider: its document ids are places (`primary:Music/a.mp3`). */
private const val EXTERNAL_STORAGE = "com.android.externalstorage.documents"

/**
 * Where a document is, the same for every library folder that lists it: the storage provider's document id
 * (`primary:Music/a.mp3`, `1234-ABCD:Music/a.mp3`), other providers' ids after their name.
 */
internal fun fileKey(authority: String?, documentId: String): String =
    if (authority == EXTERNAL_STORAGE) documentId else "$authority/$documentId"

/** The [fileKey] of a picked folder. */
internal fun treeKey(tree: Uri): String = fileKey(tree.authority, DocumentsContract.getTreeDocumentId(tree))

/** The [fileKey] of a media store file on `volume` (`external_primary` or an SD card's id such as `1234-abcd`). */
internal fun deviceKey(volume: String, path: String): String =
    (if (volume == "external_primary") "primary" else volume.uppercase()) + ":" + path

/** The [fileKey] of a media store file before Android 10, from its whole path; null where that is no storage. */
internal fun legacyDeviceKey(place: String, storage: String): String? = when {
    place.startsWith(storage) -> "primary:" + place.removePrefix(storage)
    else -> Regex("^/storage/([^/]+)/(.+)$").find(place)?.let { "${it.groupValues[1].uppercase()}:${it.groupValues[2]}" }
}

/** Whether the file or folder [key] is one of the [excluded] folders or inside one. */
internal fun isExcluded(key: String, excluded: Collection<String>): Boolean =
    excluded.any { key == it || key.startsWith("$it/") }
