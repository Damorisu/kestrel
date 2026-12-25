on run argv
	tell application id "com.mitchellh.ghostty"
		set wanted to first terminal whose id is (item 1 of argv)
		activate
		focus wanted
	end tell
end run
