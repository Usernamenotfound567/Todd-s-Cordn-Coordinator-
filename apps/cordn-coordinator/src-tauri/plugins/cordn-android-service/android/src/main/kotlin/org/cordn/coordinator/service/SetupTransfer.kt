package org.cordn.coordinator.service

import android.app.Activity
import android.app.AlertDialog
import android.net.Uri
import androidx.annotation.Keep
import java.io.File
import java.io.FileOutputStream
import java.util.UUID
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.json.JSONArray
import org.json.JSONObject

@Keep
internal class SetupTransfer(private val activity: Activity) {
    private val root = activity.noBackupFilesDir
    private var message = "Cancelled"
    private external fun transfer(root: String, path: String, password: String, source: String, version: String)

    fun run(args: TransferArgs): String {
        val uri = Uri.parse(args.uri)
        require(uri.scheme == "content") { "Choose a document provider" }
        val resolver = activity.contentResolver
        val dir = File(root, ".transfer-${UUID.randomUUID()}")
        check(dir.mkdir())
        val backup = File(dir, "setup.age")
        try {
            if (args.exporting) {
                val list = InstanceRegistry.list(root).sortedBy { it.getString("id") }
                require(list.size in 1..InstanceRegistry.MAX)
                val rows = JSONArray()
                fun collect(index: Int) {
                    if (index == list.size) {
                        CoordinationLocks.control(root, "__registry__") {
                            val current = InstanceRegistry.ensureUnlocked(root)
                            check(current.length() == list.size && (0 until current.length()).map { current.getJSONObject(it).toString() }.sorted() == list.map { it.toString() }.sorted()) { "Registry changed; try again" }
                            transfer(root.path, backup.path, args.password, rows.toString(), args.version)
                        }
                        return
                    }
                    val item = list[index]
                    val id = item.getString("id")
                    CoordinationLocks.control(root, id) {
                        check(!ReliabilitySettings.wanted(root, id)) { "Stop every coordinator before exporting" }
                        val lease = CoordinationLocks.tryLease(root, id) ?: error("Wait for all workers to stop")
                        lease.use {
                            val instance = InstanceRegistry.instanceDir(root, id)
                            val key = IdentityStore(activity, instance, IdentityStore.aliasFor(id)).existingIdentity()
                                ?: error("Initialize all coordinators before exporting")
                            rows.put(JSONObject().put("id", id).put("name", item.getString("name")).put("key", key))
                            collect(index + 1)
                        }
                    }
                }
                collect(0)
                // ACTION_CREATE_DOCUMENT returns a new document. Refuse nonempty or unknown destinations.
                val descriptor = checkNotNull(resolver.openFileDescriptor(uri, "rw"))
                descriptor.use {
                    check(it.statSize == 0L) { "Choose a new empty local file" }
                    FileOutputStream(it.fileDescriptor).use { output ->
                        backup.inputStream().use { input -> input.copyTo(output) }
                        output.fd.sync()
                    }
                }
                return "Encrypted backup exported"
            }
            checkNotNull(resolver.openInputStream(uri)).use { input ->
                backup.outputStream().use { output ->
                    val buffer = ByteArray(65536)
                    var total = 0L
                    while (true) {
                        val n = input.read(buffer)
                        if (n < 0) break
                        total += n
                        require(total <= 17L * 1024 * 1024 * 1024) { "Backup too large" }
                        output.write(buffer, 0, n)
                    }
                }
            }
            transfer(root.path, backup.path, args.password, "", args.version)
            return message
        } finally {
            dir.deleteRecursively()
        }
    }

    // Called synchronously from Rust only after complete authentication and database checks.
    @Keep fun reviewAndInstall(json: String) {
        val rows = JSONArray(json)
        val free = InstanceRegistry.MAX - InstanceRegistry.list(root).size
        val names = (0 until rows.length()).map { rows.getJSONObject(it).getString("name") }
        val summary = "${names.size} coordinators, $free free slots:\n${names.joinToString("\n")}"
        require(names.size in 1..free) { "$summary\nNot enough slots. Nothing imported." }
        val latch = CountDownLatch(1)
        var approved = false
        activity.runOnUiThread {
            if (activity.isFinishing || activity.isDestroyed) latch.countDown()
            else AlertDialog.Builder(activity).setTitle("Add all as stopped coordinators?")
                .setMessage(summary).setNegativeButton("Cancel", null)
                .setPositiveButton("Add all") { _, _ -> approved = true }
                .setOnDismissListener { latch.countDown() }.show()
        }
        if (!latch.await(5, TimeUnit.MINUTES) || !approved) return
        message = "Added: ${install(rows).joinToString(", ")}"
    }

    internal fun install(rows: JSONArray, protect: (IdentityStore, String) -> Unit = { store, key ->
        store.getOrCreate(key)
        check(store.existingIdentity() == key) { "Failed to protect imported identity" }
    }): List<String> =
        CoordinationLocks.control(root, "__registry__") {
            val registry = InstanceRegistry.ensureUnlocked(root)
            require(rows.length() in 1..(InstanceRegistry.MAX - registry.length())) { "Not enough slots" }
            val used = (0 until registry.length()).map { registry.getJSONObject(it).getString("name").lowercase() }.toMutableSet()
            val created = mutableListOf<Pair<File, IdentityStore>>()
            val added = mutableListOf<String>()
            try {
                for (i in 0 until rows.length()) {
                    val row = rows.getJSONObject(i)
                    val original = row.getString("name")
                    var name = original
                    var suffix = 2
                    while (!used.add(name.lowercase())) name = "$original (${suffix++})"
                    val id = "c${UUID.randomUUID()}"
                    check((0 until registry.length()).none { registry.getJSONObject(it).getString("id") == id })
                    val dest = InstanceRegistry.instanceDir(root, id)
                    check(dest.mkdir())
                    val store = IdentityStore(activity, dest, IdentityStore.aliasFor(id))
                    created.add(dest to store)
                    protect(store, row.getString("key").lowercase())
                    File(dest, "cordn-config.json").outputStream().use { it.write(row.getString("config").toByteArray()); it.fd.sync() }
                    check(File(row.getString("database")).renameTo(File(dest, "cordn.sqlite"))) { "Could not install database" }
                    registry.put(JSONObject().put("id", id).put("name", name).put("createdAt", System.currentTimeMillis()))
                    added.add(name)
                }
                // AtomicFile.finishWrite can log a failed rename without throwing.
                val pending = File.createTempFile(".registry-", ".tmp", root)
                try {
                    pending.outputStream().use { it.write(registry.toString().toByteArray()); it.fd.sync() }
                    check(pending.renameTo(InstanceRegistry.instancesFile(root))) { "Could not commit coordinator registry" }
                } finally {
                    pending.delete()
                }
            } catch (e: Exception) {
                created.forEach { (dir, store) -> runCatching { store.reset() }; dir.deleteRecursively() }
                throw e
            }
            added
        }
}
