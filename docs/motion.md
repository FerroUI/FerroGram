# Motion

How FerroGram moves, and why. Every animation of the application is listed here; one that is not in
the table of section 5 does not belong in the application.

The code is `crates/ferrogram-controls/src/motion.rs`. It is the only file that names a duration, a
curve or a spring. Views say what happens (`arrives`, `leaves`, `comes_and_goes`, `moved_from`,
`marks`, `beats`), not how long it takes.

## 1. What motion is for

An animation has to do at least one of these four jobs. If it does none, it is left out.

| Job | The question it answers | Example |
|---|---|---|
| Origin | Where did this come from, where does it go? | A photo grows out of its message and returns to it. |
| Continuity | Is this still the same thing? | A chat that got a message moves up in the list instead of jumping. |
| Response | Did the application notice me? | A button gives way under the finger. |
| Attention | What changed while I looked elsewhere? | A counter beats once when it grows. |

## 2. Rules

1. **The user never waits.** Input works from the first frame of every animation. A new action
   interrupts a running animation, which goes on from where it is. Nothing is delayed so that
   something else can finish.
2. **Short.** 83 to 333 ms. Reactions to a press are below 100 ms, so that they feel immediate. What
   leaves is quicker than what arrives: nobody needs to read it any more. The one exception is the
   light on a message that was looked for: it is no movement, and it stays 1.4 seconds so that the eye
   finds it.
3. **Small.** Things move by 4 to 16 pixels and scale by 2 to 6 percent. Only an object that really
   changes its place travels further.
4. **One thing leads.** At most one object per action has a connected animation; the rest of the page
   fades in around it. Lists come in as a whole or within 8 steps of 20 ms, never one row at a time.
5. **Nothing moves by itself** except what stands for something that is going on: typing, recording,
   sending, loading. These loops stop when they are out of sight.
6. **Scrolling is never animated on top.** Rows that come into view by scrolling are simply there.
   Only rows that are new, moved or removed move.
7. **Text stays readable.** Text fades and moves, it is not stretched. Only pictures, avatars, glyphs
   and whole surfaces scale.
8. **The same action looks the same everywhere.** A menu, a picker and a dialog each have one way in
   and the same way out, in every part of the application.
9. **Overshoot is for joy.** Only a reaction, a sent sticker and a beating counter go past their
   target. Surfaces and pages never bounce.
10. **Everything works without it.** With motion reduced, the same state is reached with a short fade
    or at once, and no information is lost.

## 3. Kinds of animation

All of them run in the compositor, on the GPU: the thread of the interface starts them and is free
afterwards. Layout is not animated; an element takes its new place at once, and its visual moves there.
Where the place of many things changes at once, a list says where each of them was (`moved_from`), and
only when its content changed: that is how scrolling stays free of it.

Two things keep a fast user from seeing something unfinished. An arrival is told where it ends, so
that one which begins in the middle of another still ends there. And a connected animation that finds
no place to land within 200 ms is given up, so that no picture stays behind over a page that is gone.

Stickers, custom emoji and effects that play are content and not listed here: files whose pictures are
drawn one after the other.

| Kind | Used for | Not for |
|---|---|---|
| **Connected** | One object that exists on both sides: photo and viewer, avatar and profile, story ring and the face above the story, the text that is sent | Objects that only look alike or have another shape on the other side, as a circle and a tall page; long distances across a wide window without a shared object |
| **Implicit show and hide** | Surfaces that come and go: bars, buttons, panels, notices, menus | Rows that are made while scrolling |
| **Moved from** | Rows and bubbles whose neighbours came or went, chats that change their order, marks that slide from one choice to the next | Scrolling and changes of the size of the window |
| **Spring** | What follows a finger or can be interrupted: presses, swipes, dragged panels, the viewer being pulled away, marks of a selection | Fades and colors |
| **Key frames** | Short signals with a shape of their own: a beat, a shake, a flash of a message that was looked for | Anything that has to end in a state that is not known beforehand |
| **Expression** | What follows something else without code per frame: the large avatar of a profile that shrinks while scrolling, a bar that fades as the viewer is pulled | State changes |
| **Loop** | Typing, recording, sending, loading | Decoration |

## 4. Values

Durations and curves follow the timing of Windows, springs the stiffness and damping of Material 3.

| Name | Value | For |
|---|---|---|
| `BLINK` | 83 ms | Response to pointer and press, colors |
| `QUICK` | 167 ms | What leaves, small parts that arrive |
| `STEADY` | 250 ms | Surfaces that arrive, things that change their place |
| `CALM` | 333 ms | Connected animations, whole pages on a phone |
| `STEP` | 20 ms, 8 at most | Between parts that come in together |
| `ENTER` | cubic (0, 0, 0, 1) | What arrives: fast at first, then it settles |
| `LEAVE` | cubic (1, 0, 1, 1) | What leaves |
| `MOVE` | cubic (0.55, 0.55, 0, 1) | From one place to another |
| `FADE` | linear | Opacity alone |
| Spring `FIRM` | damping 0.9, stiffness 1400 | Small parts: presses, switches |
| Spring `SOFT` | damping 0.9, stiffness 700 | Panels, rows that are swiped, the viewer |
| Spring `LIVELY` | damping 0.6, stiffness 800 | Reactions, stickers, counters |

Distances: `STEP_IN` 8 and `RISE` 16 pixels. Arriving surfaces start at 0.96, arriving marks at 0.6.
What is pressed gives way by three pixels at each side and by eight percent at most, so that a wide
row and a round button look equally firm.

## 5. Interactions

| Interaction | What moves | Kind | Job |
|---|---|---|---|
| **Everywhere** | | | |
| Press a button, a chat, a tile | It gives way by three pixels at each side and returns | Spring `FIRM` | Response |
| Menu opens | 0.96 and 8 pixels, with a fade. It closes at once: the choice is made | Show | Origin |
| Picker, on-screen keyboard | Out of the edge they stand at, and back into it | Show and hide | Origin |
| Dialog opens | 0.96 to 1 with a fade, the page behind darkens | Show and hide | Attention |
| Notice | Rises 16 pixels at the bottom, sinks when it goes | Show and hide | Attention |
| Icon changes its meaning (send and microphone, play and pause) | The new one grows in the place of the old one | Spring `FIRM` | Continuity |
| **Chat list** | | | |
| A chat gets a message | It moves to its new place, the others make room | Moved from | Continuity |
| Counter of unread messages | Comes with `LIVELY`, beats once when it grows | Key frames | Attention |
| Another folder is chosen | The mark slides to it; the list comes from the side of the folder | Spring, show | Origin |
| Somebody types | Three dots in a wave | Loop | Attention |
| **Opening a chat** | | | |
| On a wide window | The conversation fades in and rises 8 pixels; the list stays | Show | Response |
| On a phone | The page comes from the right, the avatar flies into the header; back is the reverse | Connected, show | Origin |
| A file or a chat in a tab | Its content fades in and rises 8 pixels | Show | Response |
| **Conversation** | | | |
| A message is sent or arrives | It comes up from below together with the messages above it, which make room | Moved from | Origin |
| The input grows by a line | The messages go up with it | Moved from | Continuity |
| A message with an effect is seen for the first time | The effect goes out from the emoji beside its time, over the chat, once. A press on the emoji plays it again. It waits for that press when animations are reduced | Animation from a file | Attention |
| A message is deleted | It fades and shrinks to 0.96, the others close the gap | Hide, moved from | Continuity |
| A reaction is added | It comes with `LIVELY`, the counter next to it moves over | Spring | Response |
| Clock, tick, two ticks | The new mark comes with `FIRM` | Spring | Response |
| A message is looked for (a reply, a search, a date) | Its background lights up once and fades | Key frames | Attention |
| Selecting messages | The bubbles move over and the circles come in | Moved from | Continuity |
| Swipe to answer | The bubble follows the finger, the arrow grows; it snaps at the point where it counts | Spring | Response |
| Reply, edit and link bars over the input | Rise out of the input and sink into it | Show and hide | Origin |
| Recording | The red point breathes; the level of the voice is the ring | Loop | Response |
| A video message is made | The circle with the picture of the camera grows from 0.8 over the chat, which darkens. The ring around it is the time that is over | Show and hide | Response |
| A video message is sent | The circle flies to where the message lands | Connected | Continuity |
| Button to the newest message | Comes with `FIRM`, its counter beats | Show and hide | Attention |
| The bar above the chat of a stranger | Comes down from the header, and goes up into it when it was followed or hidden | Show and hide | Attention |
| A chat gets another background | The new one fades in over the old one, a picture fades in when it is loaded | Show | Continuity |
| Files are held over a chat | The places to drop them grow from 0.96 with a fade; the one under the pointer changes its colour at once | Show and hide | Attention |
| **Photos, videos, stories** | | | |
| Open and close a photo | It grows out of its message and returns to it when that is in view | Connected | Origin |
| A photo is worked on | Its page fades in over everything, the tools of the other task fade in | Show and hide | Response |
| Open and close a video | Its picture grows out of its message, the film comes in over it; back as a photo | Connected, show | Origin |
| Next and previous | The pictures pass by in the direction of the step | Show and hide | Origin |
| Pull the viewer away | The picture follows the finger, the ground fades with the distance. Let go too early it springs back, otherwise it leaves from where it is | Spring, expression | Response |
| Open and close a story | The face flies out of its ring to its place above the story, which grows from 0.96 with a fade, and back into the ring | Connected, show | Origin |
| A story of a profile or of the archive | Out of its place among the others and back into it | Connected | Origin |
| **Texts, tags and lists** | | | |
| A voice message is written out | The text comes down below the sound, in parts as the server sends them; it goes the same way | Show and hide | Response |
| A part of Saved Messages opens | As a chat: it comes from the right, and back from the left | Show | Origin |
| Channels like the one that was joined | The row comes down below the header and goes up again | Show and hide | Response |
| A shared folder has new chats | The row comes down below the folders and goes up again | Show and hide | Response |
| A graph shows other days, or one day | The new one fades in; what was there is gone at once, for two graphs on each other cannot be read | Show | Response |
| **Articles** | | | |
| An article is there | It fades in and rises 8 pixels, all of it at once | Show | Response |
| A link leads to a part of the same article | The last 40 pixels are moved, whatever the distance | Show | Origin |
| Next and previous picture of a row | The new one comes from the direction of the step | Show | Origin |
| A folded part opens | Its content comes down from its title | Show and hide | Origin |
| A photo of it is opened | As in a chat, out of its place and back | Connected | Origin |
| **Panels and pages** | | | |
| Panel opens, closes | It slides by its width from its edge and back into it; the middle has its new width at once. One that is open from the start is there with the window | Show and hide | Origin |
| Pages of settings and of the profile | Forward from the right, back from the left, 16 pixels | Show | Origin |
| Chat header to profile | The avatar flies into the large one | Connected | Origin |
| Profile is scrolled | The large avatar shrinks into the bar | Expression | Continuity |
| Mini app | Rises out of its button, sinks when it is closed | Show and hide | Origin |
| The lock | The chats are gone at once, the page of the passcode fades in; it fades out over the chats. A wrong passcode shakes the words below it | Show and hide, key frames | Attention |

## 6. Less motion

*Settings, Appearance, Animations* follows the system, which is the default, or is one of **Full**,
**Calm** and **Off**. Where the system asks for less motion, *Calm* is used.

| | Full | Calm | Off |
|---|---|---|---|
| Connected, springs, offsets, scales | Yes | A fade of `QUICK` instead | No |
| Show and hide | Yes | Fade alone | At once |
| Loops of something that is going on | Yes | Yes, without movement | A still mark |
| GIFs, stickers and video messages | By their own settings | By their own settings | By their own settings |

## 7. Checks

- `motion.rs` has tests that no duration is longer than 333 ms, that leaving is never slower than
  arriving, and that *Calm* fades and *Off* does nothing.
- After every animation the window rests: the smoke test fails when frames are still drawn.
- The smoke test also changes chats faster than the animations are, and compares the page with one
  that was opened slowly.

## 8. Sources

- [Timing and easing](https://learn.microsoft.com/windows/apps/design/motion/timing-and-easing) and
  [connected animations](https://learn.microsoft.com/windows/apps/develop/motion/connected-animation)
  for Windows
- [Motion in Fluent 2](https://fluent2.microsoft.design/motion)
- [Springs of Material 3](https://raw.githubusercontent.com/material-components/material-components-android/master/docs/theming/Motion.md)
- [Duration of animations](https://www.nngroup.com/articles/animation-duration/), Nielsen Norman Group
- [Power saving](https://telegram.org/blog/power-saving) in Telegram
