# voice-to-text

A private recorder that turns meetings into text and a summary entirely on the Mac.

**Meeting**:
One recorded conversation and everything made from it. Stored as one folder.
_Avoid_: Session, call

**Recording**:
The raw audio of a Meeting: a Me Track and an Others Track.

**Me Track**:
What the microphone heard.
_Avoid_: Mic channel, input

**Others Track**:
What the Meeting App played.
_Avoid_: System audio, output

**Meeting App**:
A program whose microphone use suggests a Meeting, such as Zoom.

**Speech Language**:
The main language of a Meeting: English, Russian or Hebrew. Detected, or set by the user.
_Avoid_: Locale

**Transcript**:
The timestamped text of a Meeting, in the Speech Language. Never translated.

**Speaker**:
Someone heard in a Meeting: "Me", or a numbered voice the user can name.

**Turn**:
A stretch of time in which one voice speaks.

**Summary**:
The structured notes made from a Transcript. May be in another language.

**Action Item**:
A task someone took on in a Meeting, with owner, due date and timestamp.
_Avoid_: Todo, task

**Unverified**:
Marks a decision or Action Item whose timestamp is not in the Transcript.

**Processing**:
The steps that turn a Recording into a Transcript and a Summary.

**Expired**:
Audio older than the retention period. It is deleted only after the user confirms.

**Keep**:
A mark that stops a Meeting's audio from becoming Expired.
