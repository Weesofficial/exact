package com.example.charge

import android.media.MediaDescription
import android.media.browse.MediaBrowser.MediaItem
import android.media.session.MediaSession
import dev.exact.media.CatalogService

class Radio : CatalogService() {
    override fun createSession() = MediaSession(this, "Radio")

    override fun children(parentId: String): List<MediaItem> {
        if (parentId != ROOT) return emptyList()
        val news = MediaDescription.Builder().setMediaId("news").setTitle("News").build()
        return listOf(MediaItem(news, MediaItem.FLAG_PLAYABLE))
    }
}
