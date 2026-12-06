# [doesnt-untap-their-controllers]

**Text:** "Nonbasic lands don't untap during their controllers' untap steps" (Back to Basics), "They don't untap during their controllers' untap steps for as long as this artifact remains tapped" (Kill Switch)

**Tree:** `Restriction::DoesntUntap(ControllerOf(Itself))`, as the singular "doesn't untap during its controller's untap step" is with the binder's own object; the renderer says either through one named rewrite (`syn::their_controllers_untap_steps`)

**Status:** settled (b62): each permanent in its own controller's untap step, when that player untaps what they control (CR 502.3); the controller is read off each object ([each-itself]). Kill Switch's ruling: only the artifacts it tried to tap stay tapped, the `With` binder. "Their owners' untap steps" stays unread; 25 corpus abilities
