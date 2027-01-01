package rust.rlobkit

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person
import android.app.RemoteInput
import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.graphics.Rect
import android.graphics.Typeface
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import kotlin.math.min

object NotificationHelper {
    private const val CHANNEL_ID = "messages"
    private const val CHANNEL_ID_SILENT = "messages_silent"
    private const val CHANNEL_NAME = "Messages"
    private const val CHANNEL_NAME_SILENT = "Silent messages"
    private const val NOTIFICATION_ID = 1
    private const val CALL_NOTIFICATION_ID = 2
    private const val CALL_CHANNEL_ID = "calls"
    private const val CALL_CHANNEL_ID_SILENT = "calls_silent"
    private const val CALL_CHANNEL_NAME = "Calls"
    private const val CALL_CHANNEL_NAME_SILENT = "Silent calls"

    private fun ensureMessagesChannel(mgr: NotificationManager, sound: Boolean): String {
        val id = if (sound) CHANNEL_ID else CHANNEL_ID_SILENT
        if (mgr.getNotificationChannel(id) == null) {
            val channel = if (sound) {
                NotificationChannel(id, CHANNEL_NAME, NotificationManager.IMPORTANCE_DEFAULT)
            } else {
                NotificationChannel(id, CHANNEL_NAME_SILENT, NotificationManager.IMPORTANCE_LOW).apply {
                    setSound(null, null)
                }
            }
            mgr.createNotificationChannel(channel)
        }
        return id
    }

    private fun ensureCallChannel(mgr: NotificationManager, sound: Boolean): String {
        val id = if (sound) CALL_CHANNEL_ID else CALL_CHANNEL_ID_SILENT
        if (mgr.getNotificationChannel(id) == null) {
            val channel = if (sound) {
                NotificationChannel(id, CALL_CHANNEL_NAME, NotificationManager.IMPORTANCE_MAX)
            } else {
                NotificationChannel(id, CALL_CHANNEL_NAME_SILENT, NotificationManager.IMPORTANCE_HIGH).apply {
                    setSound(null, null)
                }
            }
            mgr.createNotificationChannel(channel)
        }
        return id
    }
    private const val SUMMARY_NOTIFICATION_ID = 100
    private const val GROUP_KEY = "org.mlm.rlobkit.messages"

    @JvmStatic
    fun post(
        ctx: Context,
        tag: String,
        title: String,
        body: String,
        deepLink: String,
        vibrate: Boolean,
        number: Int,
    ): Boolean {
        return try {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return false
            val mgr = ctx.getSystemService(NotificationManager::class.java) ?: return false
            val channel = ensureMessagesChannel(mgr, true)
            val builder = Notification.Builder(ctx, channel)
                .setSmallIcon(smallIcon(ctx))
                .setContentTitle(title)
                .setContentText(body)
                .setAutoCancel(true)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                builder.setStyle(Notification.BigTextStyle().bigText(body))
            }
            if (number > 0) builder.setNumber(number)
            if (vibrate) builder.setVibrate(longArrayOf(0, 250, 250, 250))
            if (deepLink.isNotEmpty()) {
                val intent = Intent(Intent.ACTION_VIEW, Uri.parse(deepLink)).apply {
                    flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
                    setPackage(ctx.packageName)
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                builder.setContentIntent(
                    PendingIntent.getActivity(ctx, tag.hashCode(), intent, flags)
                )
            }
            mgr.notify(tag, NOTIFICATION_ID, builder.build())
            true
        } catch (t: Throwable) {
            android.util.Log.w("rlobkit-notify", "post failed", t)
            false
        }
    }

    @JvmStatic
    fun canPinShortcut(ctx: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return false
        val mgr = ctx.getSystemService(ShortcutManager::class.java) ?: return false
        return mgr.isRequestPinShortcutSupported
    }

    @JvmStatic
    fun pinShortcut(
        ctx: Context,
        roomId: String,
        label: String,
        deepLink: String,
        activityClassName: String,
    ): Boolean = pinShortcutImpl(ctx, roomId, label, deepLink, activityClassName, null)

    @JvmStatic
    fun pinShortcutWithIcon(
        ctx: Context,
        roomId: String,
        label: String,
        deepLink: String,
        activityClassName: String,
        icon: ByteArray?,
    ): Boolean = pinShortcutImpl(ctx, roomId, label, deepLink, activityClassName, icon)

    private fun pinShortcutImpl(
        ctx: Context,
        roomId: String,
        label: String,
        deepLink: String,
        activityClassName: String,
        icon: ByteArray?,
    ): Boolean {
        return try {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return false
            val mgr = ctx.getSystemService(ShortcutManager::class.java) ?: return false
            if (!mgr.isRequestPinShortcutSupported) return false
            val cls = Class.forName(activityClassName)
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(deepLink), ctx, cls).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
            }
            val shortcut = ShortcutInfo.Builder(ctx, "room_home_$roomId")
                .setShortLabel(label.take(32))
                .setLongLabel(label)
                .setIcon(avatarIcon(icon, label, roomId).icon)
                .setIntent(intent)
                .build()
            mgr.updateShortcuts(listOf(shortcut))
            mgr.requestPinShortcut(shortcut, null)
        } catch (t: Throwable) {
            false
        }
    }

    @JvmStatic
    fun canBubble(ctx: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return false
        val mgr = ctx.getSystemService(NotificationManager::class.java) ?: return false
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            mgr.bubblePreference != NotificationManager.BUBBLE_PREFERENCE_NONE
        } else {
            @Suppress("DEPRECATION") mgr.areBubblesAllowed()
        }
    }

    @JvmStatic
    fun postConversation(
        ctx: Context,
        tag: String,
        title: String,
        senderName: String,
        body: String,
        deepLink: String,
        bubbleClassName: String,
        vibrate: Boolean,
        number: Int,
    ): Boolean = postConversationImpl(
        ctx, tag, title, senderName, body, deepLink, bubbleClassName, vibrate, number, null, null, null
    )

    /** Conversation notification with a media preview shown as the large icon. */
    @JvmStatic
    fun postConversationWithImage(
        ctx: Context,
        tag: String,
        title: String,
        senderName: String,
        body: String,
        deepLink: String,
        bubbleClassName: String,
        vibrate: Boolean,
        number: Int,
        image: ByteArray,
    ): Boolean = postConversationImpl(
        ctx, tag, title, senderName, body, deepLink, bubbleClassName, vibrate, number, image, null, null
    )

    @JvmStatic
    fun postConversationWithIcons(
        ctx: Context,
        tag: String,
        title: String,
        senderName: String,
        body: String,
        deepLink: String,
        bubbleClassName: String,
        vibrate: Boolean,
        number: Int,
        roomAvatar: ByteArray?,
        senderAvatar: ByteArray?,
    ): Boolean = postConversationImpl(
        ctx, tag, title, senderName, body, deepLink, bubbleClassName, vibrate, number, null, roomAvatar, senderAvatar
    )

    @JvmStatic
    fun postConversationWithIdentity(
        ctx: Context,
        tag: String,
        title: String,
        senderName: String,
        body: String,
        deepLink: String,
        bubbleClassName: String,
        vibrate: Boolean,
        number: Int,
        image: ByteArray?,
        roomAvatar: ByteArray?,
        senderAvatar: ByteArray?,
        selfName: String?,
        groupConversation: Boolean,
        sound: Boolean,
        mediaUri: String?,
        mediaMime: String?,
    ): Boolean = postConversationImpl(
        ctx, tag, title, senderName, body, deepLink, bubbleClassName, vibrate, number,
        image, roomAvatar, senderAvatar, selfName, groupConversation, sound, mediaUri, mediaMime
    )

    private fun postConversationImpl(
        ctx: Context,
        tag: String,
        title: String,
        senderName: String,
        body: String,
        deepLink: String,
        bubbleClassName: String,
        vibrate: Boolean,
        number: Int,
        image: ByteArray?,
        roomAvatar: ByteArray?,
        senderAvatar: ByteArray?,
        selfName: String? = null,
        groupConversation: Boolean = true,
        sound: Boolean = true,
        mediaUri: String? = null,
        mediaMime: String? = null,
    ): Boolean {
        return try {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                return post(ctx, tag, title, body, deepLink, vibrate, number)
            }
            val mgr = ctx.getSystemService(NotificationManager::class.java) ?: return false
            val channel = ensureMessagesChannel(mgr, sound)
            val smallRes = smallIcon(ctx)
            val senderIcon = avatarIcon(senderAvatar, senderName, tag)
            val roomIcon = avatarIcon(roomAvatar, title, tag)
            val sender = Person.Builder()
                .setName(senderName)
                .setIcon(senderIcon.icon)
                .setImportant(true)
                .build()
            val self = Person.Builder()
                .setName(selfName?.takeIf { it.isNotBlank() } ?: title)
                .build()

            val shortcutId = "conv_$tag"
            var shortcutReady = false
            if (deepLink.isNotEmpty()) {
                try {
                    val intent = Intent(Intent.ACTION_VIEW, Uri.parse(deepLink)).apply {
                        flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
                        setPackage(ctx.packageName)
                    }
                    val shortcut = ShortcutInfo.Builder(ctx, shortcutId)
                        .setShortLabel(title)
                        .setIcon(roomIcon.icon)
                        .setPersons(arrayOf(sender))
                        .setCategories(setOf(ShortcutInfo.SHORTCUT_CATEGORY_CONVERSATION))
                        .setLongLived(true)
                        .setIntent(intent)
                        .build()
                    val scMgr = ctx.getSystemService(ShortcutManager::class.java)
                    if (scMgr != null) {
                        scMgr.pushDynamicShortcut(shortcut)
                        shortcutReady = true
                    }
                } catch (t: Throwable) {
                    shortcutReady = false
                }
            }

            val existing = mgr.activeNotifications.firstOrNull {
                it.tag == tag && it.id == NOTIFICATION_ID
            }
            // The platform extractor is a hidden API; the compat one is
            // public and reads the same extras.
            val previousStyle = existing?.let {
                try {
                    NotificationCompat.MessagingStyle
                        .extractMessagingStyleFromNotification(it.notification)
                } catch (t: Throwable) {
                    null
                }
            }
            val style = Notification.MessagingStyle(self)
                .setGroupConversation(groupConversation)
            if (groupConversation) style.setConversationTitle(title)
            previousStyle?.messages?.forEach { message ->
                val senderPerson = message.person?.let { person ->
                    Person.Builder().setName(person.name).build()
                } ?: self
                val copied = Notification.MessagingStyle.Message(
                    message.text ?: "",
                    message.timestamp,
                    senderPerson
                )
                if (message.dataMimeType != null && message.dataUri != null) {
                    copied.setData(message.dataMimeType, message.dataUri)
                }
                style.addMessage(copied)
            }
            val current = Notification.MessagingStyle.Message(
                body.ifEmpty { " " },
                System.currentTimeMillis(),
                sender
            )
            if (mediaUri != null && mediaMime != null) {
                current.setData(mediaMime, Uri.parse(mediaUri))
            }
            style.addMessage(current)

            val builder = Notification.Builder(ctx, channel)
                .setSmallIcon(smallRes)
                .setStyle(style)
                .setCategory(Notification.CATEGORY_MESSAGE)
                .setAutoCancel(true)
            if (existing != null) builder.setOnlyAlertOnce(true)
            val preview = image?.let { bytes ->
                try {
                    BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
                } catch (t: Throwable) {
                    null
                }
            }
            builder.setLargeIcon(preview ?: roomIcon.bitmap)
            if (number > 0) builder.setNumber(number)
            if (vibrate) builder.setVibrate(longArrayOf(0, 250, 250, 250))
            if (shortcutReady) builder.setShortcutId(shortcutId)
            val actionFlags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            val markReadIntent = Intent(ctx, NotificationActionReceiver::class.java).apply {
                action = NotificationActionReceiver.ACTION_MARK_READ
                putExtra(NotificationActionReceiver.EXTRA_ROOM_ID, tag)
            }
            builder.addAction(
                Notification.Action.Builder(
                    roomIcon.icon,
                    "Mark read",
                    PendingIntent.getBroadcast(ctx, tag.hashCode(), markReadIntent, actionFlags),
                ).build()
            )
            val replyIntent = Intent(ctx, NotificationActionReceiver::class.java).apply {
                action = NotificationActionReceiver.ACTION_REPLY
                putExtra(NotificationActionReceiver.EXTRA_ROOM_ID, tag)
            }
            val replyPending = PendingIntent.getBroadcast(
                ctx,
                tag.hashCode() + 2,
                replyIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
            )
            val remoteInput = RemoteInput.Builder(NotificationActionReceiver.KEY_TEXT_REPLY)
                .setLabel("Reply")
                .build()
            builder.addAction(
                Notification.Action.Builder(
                    roomIcon.icon,
                    "Reply",
                    replyPending,
                )
                    .addRemoteInput(remoteInput)
                    .build()
            )
            val dismissIntent = Intent(ctx, NotificationActionReceiver::class.java).apply {
                action = NotificationActionReceiver.ACTION_DISMISS
                putExtra(NotificationActionReceiver.EXTRA_ROOM_ID, tag)
            }
            builder.setDeleteIntent(
                PendingIntent.getBroadcast(ctx, tag.hashCode() + 1, dismissIntent, actionFlags)
            )
            if (deepLink.isNotEmpty()) {
                val intent = Intent(Intent.ACTION_VIEW, Uri.parse(deepLink)).apply {
                    flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
                    setPackage(ctx.packageName)
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                builder.setContentIntent(
                    PendingIntent.getActivity(ctx, tag.hashCode(), intent, flags)
                )
            }
            if (bubbleClassName.isNotEmpty() && canBubble(ctx)) {
                try {
                    val cls = Class.forName(bubbleClassName)
                    val bubbleIntent = Intent(ctx, cls).setAction(Intent.ACTION_VIEW)
                    if (deepLink.isNotEmpty()) bubbleIntent.data = Uri.parse(deepLink)
                    bubbleIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_MULTIPLE_TASK)
                    val pending = PendingIntent.getActivity(
                        ctx,
                        tag.hashCode() xor 0x2b2b,
                        bubbleIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
                    )
                    val meta = Notification.BubbleMetadata.Builder(
                        pending,
                        roomIcon.icon,
                    )
                        .setDesiredHeight((ctx.resources.displayMetrics.density * 480).toInt())
                        .setSuppressNotification(false)
                        .build()
                    builder.setBubbleMetadata(meta)
                } catch (t: Throwable) {
                }
            }
            builder.setGroup(GROUP_KEY)
            mgr.notify(tag, NOTIFICATION_ID, builder.build())
            updateSummary(ctx)
            true
        } catch (t: Throwable) {
            android.util.Log.w("rlobkit-notify", "postConversation failed", t)
            false
        }
    }

    /** Post (or replace) a ringing-call notification for the room tagged `tag`. */
    @JvmStatic
    fun postCall(
        ctx: Context,
        tag: String,
        title: String,
        body: String,
        deepLink: String,
        vibrate: Boolean,
        fullScreen: Boolean = false,
        sound: Boolean = true,
    ): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return false
        return try {
            val mgr = ctx.getSystemService(NotificationManager::class.java) ?: return false
            val channel = ensureCallChannel(mgr, sound)
            val smallRes = smallIcon(ctx)
            val builder = Notification.Builder(ctx, channel)
                .setSmallIcon(smallRes)
                .setContentTitle(title)
                .setContentText(body)
                .setCategory(Notification.CATEGORY_CALL)
                .setAutoCancel(true)
                .setOngoing(true)
            if (vibrate) builder.setVibrate(longArrayOf(0, 500, 500, 500))
            if (deepLink.isNotEmpty()) {
                val intent = Intent(Intent.ACTION_VIEW, Uri.parse(deepLink)).apply {
                    flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
                    setPackage(ctx.packageName)
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
                val pending = PendingIntent.getActivity(ctx, tag.hashCode(), intent, flags)
                builder.setContentIntent(pending)
                if (fullScreen) builder.setFullScreenIntent(pending, true)
            }
            val actionFlags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            val declineIntent = Intent(ctx, NotificationActionReceiver::class.java).apply {
                action = NotificationActionReceiver.ACTION_DECLINE_CALL
                putExtra(NotificationActionReceiver.EXTRA_ROOM_ID, tag)
            }
            builder.addAction(
                Notification.Action.Builder(
                    Icon.createWithResource(ctx, smallRes),
                    "Decline",
                    PendingIntent.getBroadcast(ctx, tag.hashCode() + 2, declineIntent, actionFlags),
                ).build()
            )
            mgr.notify(tag, CALL_NOTIFICATION_ID, builder.build())
            true
        } catch (t: Throwable) {
            false
        }
    }

    @JvmStatic
    fun cancelCall(ctx: Context, tag: String) {
        try {
            ctx.getSystemService(NotificationManager::class.java)?.cancel(tag, CALL_NOTIFICATION_ID)
        } catch (t: Throwable) {
        }
    }

    @JvmStatic
    fun cancelConversation(ctx: Context, tag: String, keepBubbled: Boolean) {
        try {
            val mgr = ctx.getSystemService(NotificationManager::class.java)
                ?: return updateSummary(ctx)
            val active = mgr.activeNotifications.firstOrNull {
                it.tag == tag && it.id == NOTIFICATION_ID
            }
            if (active == null) {
                cancelTagged(ctx, mgr, tag)
                return updateSummary(ctx)
            }
            if (!keepBubbled || Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                cancelTagged(ctx, mgr, tag)
                return updateSummary(ctx)
            }
            val notif = active.notification
            val meta = notif.bubbleMetadata
            val flagged = (notif.flags and Notification.FLAG_BUBBLE) != 0
            val suppressed = meta?.isNotificationSuppressed == true
            val bubbleIntent = meta?.intent
            val bubbleIcon = meta?.icon
            if (meta == null || bubbleIntent == null || bubbleIcon == null || (!flagged && !suppressed)) {
                cancelTagged(ctx, mgr, tag)
                return updateSummary(ctx)
            }
            if (suppressed) return updateSummary(ctx)
            val bubble = Notification.BubbleMetadata.Builder(bubbleIntent, bubbleIcon)
                .setSuppressNotification(true)
            if (meta.desiredHeightResId != 0) {
                bubble.setDesiredHeightResId(meta.desiredHeightResId)
            } else if (meta.desiredHeight > 0) {
                bubble.setDesiredHeight(meta.desiredHeight)
            }
            meta.deleteIntent?.let { bubble.setDeleteIntent(it) }
            if (meta.autoExpandBubble) bubble.setAutoExpandBubble(true)
            val updated = try {
                Notification.Builder.recoverBuilder(ctx, notif)
                    .setBubbleMetadata(bubble.build())
                    .setOnlyAlertOnce(true)
                    .build()
            } catch (t: Throwable) {
                null
            }
            if (updated != null) {
                mgr.notify(tag, NOTIFICATION_ID, updated)
            } else {
                cancelTagged(ctx, mgr, tag)
            }
            updateSummary(ctx)
        } catch (t: Throwable) {
        }
    }

    @JvmStatic
    fun cancel(ctx: Context, tag: String) {
        try {
            ctx.getSystemService(NotificationManager::class.java)?.let { mgr ->
                cancelTagged(ctx, mgr, tag)
            }
        } catch (t: Throwable) {
            // Nothing to clean up when the manager is unavailable.
        }
        updateSummary(ctx)
    }

    /** Cancel a room notification and its conversation shortcut. */
    private fun cancelTagged(ctx: Context, mgr: NotificationManager, tag: String) {
        mgr.cancel(tag, NOTIFICATION_ID)
        try {
            ctx.getSystemService(ShortcutManager::class.java)
                ?.removeDynamicShortcuts(listOf("conv_$tag"))
        } catch (t: Throwable) {
        }
    }

    /** Post or clear the grouped summary for the active conversation notifications. */
    private fun updateSummary(ctx: Context) {
        try {
            val mgr = ctx.getSystemService(NotificationManager::class.java) ?: return
            val active = mgr.activeNotifications.filter { it.notification.group == GROUP_KEY }
            val hasSummary = active.any {
                it.id == SUMMARY_NOTIFICATION_ID &&
                    (it.notification.flags and Notification.FLAG_GROUP_SUMMARY) != 0
            }
            val children = active.filter {
                (it.notification.flags and Notification.FLAG_GROUP_SUMMARY) == 0
            }
            if (children.isEmpty()) {
                if (hasSummary) mgr.cancel(SUMMARY_NOTIFICATION_ID)
                return
            }
            if (children.size == 1 && !hasSummary) return
            val launch = ctx.packageManager.getLaunchIntentForPackage(ctx.packageName)
                ?: Intent(Intent.ACTION_MAIN).apply {
                    addCategory(Intent.CATEGORY_LAUNCHER)
                    setPackage(ctx.packageName)
                }
            launch.flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            val pending = PendingIntent.getActivity(
                ctx,
                SUMMARY_NOTIFICATION_ID,
                launch,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            val text = "${children.size} conversations"
            val summary = Notification.Builder(ctx, CHANNEL_ID)
                .setSmallIcon(smallIcon(ctx))
                .setContentTitle(text)
                .setContentText(text)
                .setContentIntent(pending)
                .setGroup(GROUP_KEY)
                .setGroupSummary(true)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .setGroupAlertBehavior(Notification.GROUP_ALERT_CHILDREN)
                .build()
            mgr.notify(SUMMARY_NOTIFICATION_ID, summary)
        } catch (t: Throwable) {
        }
    }

    private data class AvatarIcon(val icon: Icon, val bitmap: Bitmap)

    private const val AVATAR_ICON_SIZE = 256
    private val AVATAR_PALETTE = intArrayOf(
        0xFFC6F68D.toInt(), 0xFF8FE8C8.toInt(), 0xFF8FE3F0.toInt(), 0xFFB3D1FF.toInt(),
        0xFFD6B8FF.toInt(), 0xFFFFB3CE.toInt(), 0xFFFFC894.toInt(), 0xFFF2DE8A.toInt(),
    )
    private val AVATAR_CONTENT = intArrayOf(
        0xFF213600.toInt(), 0xFF003828.toInt(), 0xFF00363C.toInt(), 0xFF001E4A.toInt(),
        0xFF2A0066.toInt(), 0xFF4A0026.toInt(), 0xFF4A2600.toInt(), 0xFF3D3200.toInt(),
    )

    private fun avatarIcon(bytes: ByteArray?, name: String, key: String): AvatarIcon {
        val bitmap = bytes?.let(::decodeAvatar) ?: initialsAvatar(name, key)
        return AvatarIcon(Icon.createWithAdaptiveBitmap(bitmap), bitmap)
    }

    private fun decodeAvatar(bytes: ByteArray): Bitmap? {
        return try {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            val width = bounds.outWidth
            val height = bounds.outHeight
            if (width < 8 || height < 8) return null
            var sample = 1
            while (min(width, height) / (sample * 2) >= AVATAR_ICON_SIZE) sample *= 2
            val source = BitmapFactory.decodeByteArray(
                bytes,
                0,
                bytes.size,
                BitmapFactory.Options().apply { inSampleSize = sample },
            ) ?: return null
            val side = min(source.width, source.height)
            val left = (source.width - side) / 2
            val top = (source.height - side) / 2
            val output = Bitmap.createBitmap(
                AVATAR_ICON_SIZE,
                AVATAR_ICON_SIZE,
                Bitmap.Config.ARGB_8888,
            )
            val canvas = Canvas(output)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
            val size = AVATAR_ICON_SIZE.toFloat()
            canvas.drawCircle(size / 2f, size / 2f, size / 2f, paint)
            paint.xfermode = PorterDuffXfermode(PorterDuff.Mode.SRC_IN)
            canvas.drawBitmap(
                source,
                Rect(left, top, left + side, top + side),
                Rect(0, 0, AVATAR_ICON_SIZE, AVATAR_ICON_SIZE),
                paint,
            )
            output
        } catch (t: Throwable) {
            null
        }
    }

    private fun initialsAvatar(name: String, key: String): Bitmap {
        var hash = -0x7EE3623B
        for (byte in key.toByteArray()) {
            hash = (hash xor (byte.toInt() and 0xFF)) * 0x01000193
        }
        val paletteIndex = (hash and Int.MAX_VALUE) % AVATAR_PALETTE.size
        val size = AVATAR_ICON_SIZE
        val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        paint.color = AVATAR_PALETTE[paletteIndex]
        canvas.drawCircle(size / 2f, size / 2f, size / 2f, paint)
        paint.color = AVATAR_CONTENT[paletteIndex]
        paint.textAlign = Paint.Align.CENTER
        paint.textSize = size * 0.33f
        paint.typeface = Typeface.DEFAULT_BOLD
        canvas.drawText(
            initials(name),
            size / 2f,
            size / 2f - (paint.descent() + paint.ascent()) / 2f,
            paint,
        )
        return bitmap
    }

    private fun initials(name: String): String {
        val clean = name.trim()
        if (clean.startsWith("@")) {
            return clean.substringAfter("@").substringBefore(":").take(2).uppercase()
        }
        val words = clean.split(" ").filter { it.isNotBlank() }
        return when {
            words.isEmpty() -> "?"
            words.size == 1 -> words[0].take(2).uppercase()
            else -> "${words[0].first()}${words[1].first()}".uppercase()
        }
    }

    private fun smallIcon(ctx: Context): Int {
        for (name in listOf("ic_notif_status_bar", "ic_notification")) {
            val id = try {
                ctx.resources.getIdentifier(name, "drawable", ctx.packageName)
            } catch (t: Throwable) {
                0
            }
            if (id != 0) return id
        }
        return android.R.drawable.stat_notify_chat
    }
}
