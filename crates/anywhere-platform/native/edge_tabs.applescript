-- Edge live tab inspection and single-tab control.
-- Caller binds every event to a captured running PID and checks window+tab IDs.
on strip_delims(raw, replacement)
	if raw is missing value then return ""
	set s to raw as text
	set prev to AppleScript's text item delimiters
	set AppleScript's text item delimiters to {character id 30, character id 31, return, linefeed}
	set parts to every text item of s
	set AppleScript's text item delimiters to replacement
	set cleaned to parts as text
	set AppleScript's text item delimiters to prev
	return cleaned
end strip_delims

on list_tabs()
	tell application id "com.microsoft.edgemac"
		set rs to character id 30
		set fs to character id 31
		set rowsOut to {}
		set wList to windows
		set wCount to count of wList
		if wCount > 64 then set wCount to 64
		set totalTabs to 0
		repeat with wi from 1 to wCount
			set w to item wi of wList
			set wId to my strip_delims(id of w, "")
			set wTitle to my strip_delims(name of w, " ")
			set wMode to my strip_delims(mode of w, "")
			set wIdx to (index of w) as integer
			set activeIdx to (active tab index of w) as integer
			set tList to tabs of w
			set tCount to count of tList
			repeat with ti from 1 to tCount
				set totalTabs to totalTabs + 1
				if totalTabs > 500 then exit repeat
				set t to item ti of tList
				set tId to my strip_delims(id of t, "")
				set tTitle to my strip_delims(title of t, " ")
				set tUrl to my strip_delims(URL of t, "")
				set isActive to "0"
				if ti is activeIdx then set isActive to "1"
				set end of rowsOut to wId & fs & (wIdx as text) & fs & wMode & fs & wTitle & fs & tId & fs & (ti as text) & fs & isActive & fs & tTitle & fs & tUrl
			end repeat
			if totalTabs > 500 then exit repeat
		end repeat
		set prev to AppleScript's text item delimiters
		set AppleScript's text item delimiters to rs
		set joined to rowsOut as text
		set AppleScript's text item delimiters to prev
		return joined
	end tell
end list_tabs

on activate_tab(targetWinId, targetTabId)
	tell application id "com.microsoft.edgemac"
		set wList to windows
		repeat with w in wList
			if ((id of w) as text) is targetWinId then
				set tList to tabs of w
				set tCount to count of tList
				repeat with ti from 1 to tCount
					set t to item ti of tList
					if ((id of t) as text) is targetTabId then
						if minimized of w then set minimized of w to false
						set active tab index of w to ti
						set index of w to 1
						return "1"
					end if
				end repeat
				return "0"
			end if
		end repeat
		return "0"
	end tell
end activate_tab

on close_tab(targetWinId, targetTabId)
	tell application id "com.microsoft.edgemac"
		set wList to windows
		repeat with w in wList
			if ((id of w) as text) is targetWinId then
				set tList to tabs of w
				repeat with t in tList
					if ((id of t) as text) is targetTabId then
						close t
						return "1"
					end if
				end repeat
				return "0"
			end if
		end repeat
		return "0"
	end tell
end close_tab
