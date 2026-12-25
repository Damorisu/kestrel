use AppleScript version "2.4"
use framework "AppKit"
use scripting additions

on run argv
	set {programText, folderText, idText, windowText} to argv
	set theSpace to current application's NSWorkspace's sharedWorkspace()
	set earlierApp to theSpace's frontmostApplication()
	tell application id "com.mitchellh.ghostty"
		set wasFront to frontmost and (count of windows) > 0
		if wasFront then
			set earlierWindow to front window
			set earlierTab to selected tab of earlierWindow
		end if
		set cfg to new surface configuration
		set initial working directory of cfg to folderText
		set command of cfg to "\"$KESTREL_BIN\" terminal \"$KESTREL_TERMINAL\""
		set environment variables of cfg to {"KESTREL_BIN=" & programText, "KESTREL_TERMINAL=" & idText}
		set madeTab to missing value
		if windowText is not "" then
			try
				set madeTab to new tab in (first window whose id is windowText) with configuration cfg
			end try
		end if
		if madeTab is missing value then
			set madeWindow to new window with configuration cfg
			set madeTab to selected tab of madeWindow
			set windowText to id of madeWindow as text
		end if
		set answer to windowText & " " & (id of focused terminal of madeTab as text)
		if wasFront then
			select tab earlierTab
			activate window earlierWindow
		end if
	end tell
	if not wasFront and earlierApp is not missing value then
		repeat 60 times
			current application's NSRunLoop's currentRunLoop()'s runUntilDate:(current application's NSDate's dateWithTimeIntervalSinceNow:0.005)
			if (theSpace's frontmostApplication()'s processIdentifier() as integer) is not (earlierApp's processIdentifier() as integer) then
				earlierApp's activateWithOptions:0
				exit repeat
			end if
		end repeat
	end if
	return answer
end run
