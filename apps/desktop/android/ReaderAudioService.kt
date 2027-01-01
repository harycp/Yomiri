@file:Suppress("DEPRECATION")
package app.yomiri.reader

import android.app.*
import android.content.*
import android.media.*
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.*
import android.speech.tts.*
import app.tauri.annotation.InvokeArg
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import org.json.JSONArray
import java.util.Locale

@InvokeArg
class Clip {
    var text = ""
    var excerpt = ""
    var lang = ""
    var pause = 0
}

@InvokeArg
class Playback {
    var action = ""
    var token = ""
    var index = 0
    var offset = 0
    var rate = 1f
    var voice = ""
    var deadline = 0L
    var unplug = true
    var bookId = ""
    var chapter = 0
    var progress: app.tauri.plugin.Channel? = null
    var clips: List<Clip> = emptyList()
}

private fun Voice.availableOffline() = !isNetworkConnectionRequired &&
    features?.contains(TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED) != true

// Keep text in process. Never put a chapter into an Intent, notification or log.
object ReaderAudio {
    var request: Playback? = null
    var state = "idle"
    var service: ReaderAudioService? = null

    fun dispatch(ctx: Context, invoke: Invoke) {
        val args = invoke.parseArgs(Playback::class.java)
        if (args.action == "voices") {
            val main = Handler(Looper.getMainLooper())
            var engine: TextToSpeech? = null
            var resolved = false
            fun complete(success: Boolean) {
                if (resolved) return
                resolved = true
                main.removeCallbacksAndMessages(null)
                val voices = JSONArray()
                try {
                    if (success) {
                        engine?.voices?.filter { it.availableOffline() }?.forEach {
                            voices.put(JSObject().apply { put("name", it.name); put("lang", it.locale.toLanguageTag()) })
                        }
                    }
                    invoke.resolve(JSObject().apply { put("voices", voices) })
                } catch (_: Exception) {
                    invoke.reject("audio_unavailable")
                } finally { engine?.shutdown() }
            }
            engine = TextToSpeech(ctx.applicationContext) { status ->
                main.post { complete(status == TextToSpeech.SUCCESS) }
            }
            main.postDelayed({ complete(false) }, 12000)
            return
        }
        if (args.action == "start") {
            service?.replaceQueue()
            request = args
            state = "loading"
            val intent = Intent(ctx, ReaderAudioService::class.java).putExtra("token", args.token)
            try {
                if (Build.VERSION.SDK_INT >= 26) ctx.startForegroundService(intent) else ctx.startService(intent)
            } catch (_: Exception) {
                state = "error"
                args.clips = emptyList()
                service?.finish("error")
            }
        } else if (request?.token == args.token && request?.clips?.isNotEmpty() == true) {
            when (args.action) {
                "stop" -> {
                    service?.finish("stopped")
                    state = "stopped"
                    request = null
                }
                "pause" -> {
                    state = "paused"
                    service?.pause(false)
                }
                "play" -> if (state == "paused") {
                    state = "loading"
                    service?.play()
                }
                "timer" -> {
                    request?.deadline = args.deadline
                    request?.unplug = args.unplug
                    service?.scheduleDeadline()
                }
            }
        }
        invoke.resolve(JSObject().apply {
            put("state", if (args.token == request?.token) state else "stopped")
            put("index", request?.takeIf { it.token == args.token }?.index ?: 0)
        })
    }
}

class ReaderAudioService : Service() {
    private lateinit var session: MediaSession
    private lateinit var manager: AudioManager
    private val handler = Handler(Looper.getMainLooper())
    private val attrs = AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build()
    private var engine: TextToSpeech? = null
    private var ready = false
    private var initialization = 0L
    private var generation = 0L
    private var focus: AudioFocusRequest? = null
    private var acquired = false
    private var interrupted = false
    private var closed = false
    private val request get() = ReaderAudio.request
    private val playing get() = ReaderAudio.state == "playing"
    private val id get() = resources.configuration.locales[0].language in listOf("in", "id")
    private val timeout = Runnable { finish("sleep") }
    private val startup = Runnable { if (!ready) finish("error") }
    private val watchdog = Runnable { finish("error") }
    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (request?.unplug == true && intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) pause(false)
        }
    }
    private val changes = AudioManager.OnAudioFocusChangeListener { change ->
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> pause(false)
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT, AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK ->
                if (playing) pause(true)
            AudioManager.AUDIOFOCUS_GAIN -> if (interrupted) play()
        }
    }
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        ReaderAudio.service = this
        manager = getSystemService(AudioManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            val channel = NotificationChannel("reader", if (id) "Baca suara" else "Read aloud", NotificationManager.IMPORTANCE_LOW)
            getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
            focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(attrs).setWillPauseWhenDucked(true).setOnAudioFocusChangeListener(changes).build()
        }
        session = MediaSession(this, "Yomiri").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = play()
                override fun onPause() = pause(false)
                override fun onSkipToNext() = step(1)
                override fun onSkipToPrevious() = step(-1)
                override fun onStop() = finish("stopped")
            })
            isActive = true
        }
        val filter = IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(noisy, filter, RECEIVER_NOT_EXPORTED)
        else registerReceiver(noisy, filter)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action
        if (action != null) {
            if (request?.clips?.isNotEmpty() != true) {
                stopSelfResult(startId)
                return START_NOT_STICKY
            }
            if (intent.getStringExtra("token") == request?.token) {
                when (action) {
                    "prev" -> step(-1)
                    "next" -> step(1)
                    "pause" -> pause(false)
                    "play" -> play()
                    "stop" -> finish("stopped")
                }
            }
            return START_NOT_STICKY
        }
        val current = request
        if (current == null || current.clips.isEmpty()) {
            stopSelfResult(startId)
            return START_NOT_STICKY
        }
        if (intent?.getStringExtra("token") != current.token) return START_NOT_STICKY
        closed = false
        notifyPlayer()
        scheduleDeadline()
        if (engine == null) {
            val ticket = ++initialization
            handler.postDelayed(startup, 15000)
            engine = try { TextToSpeech(applicationContext) { status ->
                handler.post {
                    if (closed || ticket != initialization || ReaderAudio.service !== this) return@post
                    handler.removeCallbacks(startup)
                    if (status != TextToSpeech.SUCCESS) finish("error")
                    else {
                        ready = true
                        engine?.setAudioAttributes(attrs)
                        engine?.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
                            override fun onStart(key: String) { handler.post {
                                if (key != generation.toString() || !playing) return@post
                                savePosition()
                            } }
                            override fun onDone(key: String) { handler.post {
                                if (!playing || key != generation.toString()) return@post
                                handler.removeCallbacks(watchdog)
                                val r = request ?: return@post
                                val delay = r.clips.getOrNull(r.index)?.pause ?: 0
                                handler.postDelayed({
                                    if (playing && key == generation.toString()) {
                                        if (r.index + 1 >= r.clips.size) finish("ended") else step(1)
                                    }
                                }, delay.toLong())
                            } }
                            override fun onError(key: String) { handler.post {
                                if (key == generation.toString()) finish("error")
                            } }
                        })
                        if (ReaderAudio.state == "loading") play()
                    }
                }
            } } catch (_: Exception) {
                finish("error")
                null
            }
        } else if (ready && ReaderAudio.state == "loading") play()
        return START_NOT_STICKY
    }

    private fun savePosition() {
        val r = request ?: return
        val clip = r.clips.getOrNull(r.index) ?: return
        r.progress?.send(JSObject().apply {
            put("bookId", r.bookId)
            put("position", JSObject().apply {
                put("index", r.offset + r.index)
                put("chapter", r.chapter)
                put("excerpt", clip.excerpt)
            })
        })
    }

    fun replaceQueue() {
        generation++
        interrupted = false
        handler.removeCallbacks(timeout)
        handler.removeCallbacks(watchdog)
        engine?.stop()
        releaseFocus()
    }

    fun scheduleDeadline() {
        handler.removeCallbacks(timeout)
        val until = request?.deadline ?: 0
        if (until > 0) handler.postDelayed(timeout, maxOf(0L, until - System.currentTimeMillis()))
    }

    private fun acquire(): Boolean {
        if (!acquired) {
            val status = if (Build.VERSION.SDK_INT >= 26) manager.requestAudioFocus(requireNotNull(focus))
                else manager.requestAudioFocus(changes, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN)
            acquired = status == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
        }
        return acquired
    }

    private fun releaseFocus() {
        if (!acquired) return
        acquired = false
        if (Build.VERSION.SDK_INT >= 26) manager.abandonAudioFocusRequest(requireNotNull(focus))
        else manager.abandonAudioFocus(changes)
    }

    fun play() {
        if (closed || playing || request?.clips?.isEmpty() != false) return
        try { speakCurrent() } catch (_: Exception) { finish("error") }
    }

    private fun speakCurrent() {
        val r = request ?: return
        if (!ready) { ReaderAudio.state = "loading"; return }
        if (r.deadline > 0 && r.deadline <= System.currentTimeMillis()) return finish("sleep")
        val clip = r.clips.getOrNull(r.index) ?: return finish("ended")
        interrupted = false
        if (!acquire()) return finish("error")
        val tts = engine ?: return
        val voices = tts.voices?.filter { it.availableOffline() }.orEmpty()
        val lang = Locale.forLanguageTag(clip.lang).language
        val voice = voices.find { it.name == r.voice } ?: voices.find { it.locale.language == lang }
            ?: voices.firstOrNull() ?: return finish("error")
        generation++
        tts.stop()
        if (tts.setVoice(voice) != TextToSpeech.SUCCESS || tts.voice?.isNetworkConnectionRequired != false) return finish("error")
        if (tts.setSpeechRate(r.rate) != TextToSpeech.SUCCESS) return finish("error")
        if (!playing) { ReaderAudio.state = "playing"; notifyPlayer() }
        handler.removeCallbacks(watchdog)
        val budgetMs = (clip.text.length * 200L / r.rate).toLong() + 15000L
        handler.postDelayed(watchdog, budgetMs.coerceIn(45000L, 270000L))
        if (tts.speak(clip.text, TextToSpeech.QUEUE_FLUSH, null, generation.toString()) == TextToSpeech.ERROR) finish("error")
    }

    private fun step(delta: Int) {
        val r = request ?: return
        if (closed || interrupted || r.clips.isEmpty()) return
        val target = r.index + delta
        if (target !in r.clips.indices) return
        r.index = target
        if (playing) {
            try { speakCurrent() } catch (_: Exception) { finish("error") }
        } else {
            if (ReaderAudio.state == "paused") savePosition()
            notifyPlayer()
        }
    }

    fun pause(transient: Boolean) {
        if (closed || request?.clips?.isEmpty() != false) return
        interrupted = transient
        generation++
        handler.removeCallbacks(watchdog)
        engine?.stop()
        if (!transient) releaseFocus()
        ReaderAudio.state = "paused"
        notifyPlayer()
    }

    private fun notifyPlayer() {
        val token = request?.token ?: return
        val active = playing || ReaderAudio.state == "loading"
        val state = when {
            playing -> PlaybackState.STATE_PLAYING
            active -> PlaybackState.STATE_BUFFERING
            else -> PlaybackState.STATE_PAUSED
        }
        session.setPlaybackState(PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or
                PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_STOP)
            .setState(state, PlaybackState.PLAYBACK_POSITION_UNKNOWN, if (playing) 1f else 0f).build())
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, "reader") else Notification.Builder(this)
        fun button(icon: Int, action: String, title: String): Notification.Action {
            val intent = Intent(this, ReaderAudioService::class.java).setAction(action)
                .setData(android.net.Uri.Builder().scheme("yomiri").authority("audio").appendPath(token).build())
                .putExtra("token", token)
            return Notification.Action.Builder(icon, title, PendingIntent.getService(this, 0, intent,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)).build()
        }
        val launch = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE)
        startForeground(56, builder.setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle("Yomiri").setContentText(if (id) "Baca suara" else "Read aloud")
            .setVisibility(Notification.VISIBILITY_PUBLIC).setOnlyAlertOnce(true).setContentIntent(launch)
            .addAction(button(android.R.drawable.ic_media_previous,"prev",if(id) "Sebelumnya" else "Previous"))
            .addAction(if (active) button(android.R.drawable.ic_media_pause,"pause",if(id) "Jeda" else "Pause")
                else button(android.R.drawable.ic_media_play,"play",if(id) "Putar" else "Play"))
            .addAction(button(android.R.drawable.ic_media_next,"next",if(id) "Berikutnya" else "Next"))
            .addAction(button(android.R.drawable.ic_menu_close_clear_cancel,"stop",if(id) "Berhenti" else "Stop"))
            .setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0,1,2))
            .build())
    }

    fun finish(reason: String) {
        if (closed) return
        closed = true
        generation++
        interrupted = false
        handler.removeCallbacksAndMessages(null)
        engine?.stop()
        engine?.shutdown()
        engine = null
        ready = false
        releaseFocus()
        ReaderAudio.state = reason
        request?.clips = emptyList()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }
    override fun onTaskRemoved(rootIntent: Intent?) { finish("stopped") }
    override fun onDestroy() {
        if (!closed && ReaderAudio.service === this) finish("stopped")
        handler.removeCallbacksAndMessages(null)
        if (ReaderAudio.service === this) ReaderAudio.service = null
        engine?.shutdown()
        session.release()
        unregisterReceiver(noisy)
        super.onDestroy()
    }
}
