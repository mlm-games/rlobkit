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
import android.graphics.drawable.Icon
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat

object NotificationHelper {
    private const val CHANNEL_ID = "messages"
    private const val CHANNEL_NAME = "Messages"
    private const val NOTIFICATION_ID = 1
    private const val CALL_NOTIFICATION_ID = 2
    private const val CALL_CHANNEL_ID = "calls"
    private const val CALL_CHANNEL_NAME = "Calls"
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
            if (mgr.getNotificationChannel(CHANNEL_ID) == null) {
                mgr.createNotificationChannel(
                    NotificationChannel(CHANNEL_ID, CHANNEL_NAME, NotificationManager.IMPORTANCE_HIGH)
                )
            }
            val builder = Notification.Builder(ctx, CHANNEL_ID)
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
                .setIcon(Icon.createWithResource(ctx, smallIcon(ctx)))
                .setIntent(intent)
                .build()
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
        ctx, tag, title, senderName, body, deepLink, bubbleClassName, vibrate, number, null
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
        ctx, tag, title, senderName, body, deepLink, bubbleClassName, vibrate, number, image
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
    ): Boolean {
        return try {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
                return post(ctx, tag, title, body, deepLink, vibrate, number)
            }
            val mgr = ctx.getSystemService(NotificationManager::class.java) ?: return false
            if (mgr.getNotificationChannel(CHANNEL_ID) == null) {
                mgr.createNotificationChannel(
                    NotificationChannel(CHANNEL_ID, CHANNEL_NAME, NotificationManager.IMPORTANCE_HIGH)
                )
            }
            val smallRes = smallIcon(ctx)
            val sender = Person.Builder()
                .setName(senderName)
                .setIcon(Icon.createWithResource(ctx, smallRes))
                .setImportant(true)
                .build()
            val self = Person.Builder().setName(title).build()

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
                        .setIcon(Icon.createWithResource(ctx, smallRes))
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
                .setConversationTitle(title)
                .setGroupConversation(true)
            previousStyle?.messages?.forEach { message ->
                val senderPerson = message.person?.let { person ->
                    Person.Builder().setName(person.name).build()
                } ?: self
                style.addMessage(message.text ?: "", message.timestamp, senderPerson)
            }
            style.addMessage(body, System.currentTimeMillis(), sender)

            val builder = Notification.Builder(ctx, CHANNEL_ID)
                .setSmallIcon(smallRes)
                .setStyle(style)
                .setCategory(Notification.CATEGORY_MESSAGE)
                .setAutoCancel(true)
            if (existing != null) builder.setOnlyAlertOnce(true)
            if (image != null) {
                try {
                    android.graphics.BitmapFactory.decodeByteArray(image, 0, image.size)
                        ?.let { builder.setLargeIcon(it) }
                } catch (t: Throwable) {
                }
            }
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
                    Icon.createWithResource(ctx, smallRes),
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
                    Icon.createWithResource(ctx, smallRes),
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
                    bubbleIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                    val pending = PendingIntent.getActivity(
                        ctx,
                        tag.hashCode() xor 0x2b2b,
                        bubbleIntent,
                        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE,
                    )
                    val meta = Notification.BubbleMetadata.Builder(
                        pending,
                        Icon.createWithResource(ctx, smallRes),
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
    ): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return false
        return try {
            val mgr = ctx.getSystemService(NotificationManager::class.java) ?: return false
            if (mgr.getNotificationChannel(CALL_CHANNEL_ID) == null) {
                mgr.createNotificationChannel(
                    NotificationChannel(
                        CALL_CHANNEL_ID,
                        CALL_CHANNEL_NAME,
                        NotificationManager.IMPORTANCE_HIGH,
                    )
                )
            }
            val smallRes = smallIcon(ctx)
            val builder = Notification.Builder(ctx, CALL_CHANNEL_ID)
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
                builder.setContentIntent(
                    PendingIntent.getActivity(ctx, tag.hashCode(), intent, flags)
                )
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

    private fun smallIcon(ctx: Context): Int {
        val icon = try {
            ctx.applicationInfo.icon
        } catch (t: Throwable) {
            0
        }
        return if (icon != 0) icon else android.R.drawable.sym_def_app_icon
    }
}
