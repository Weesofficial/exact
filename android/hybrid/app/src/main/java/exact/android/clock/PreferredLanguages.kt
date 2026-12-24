package exact.android

import android.os.LocaleList

// The display tag and the ordered preferences can differ. A comma cannot occur in a tag.
internal fun preferredLanguages(display: String): String =
    "$display,${LocaleList.getDefault().toLanguageTags()}"
