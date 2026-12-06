# [instead-last-of-may]

**Text:** "When this creature enters, you may search your library for a basic land card, reveal it, then shuffle and put that card on top. If you control a Dragon, put that card onto the battlefield tapped instead" (Embermouth Sentinel)

**Tree:** an `Instead` after a `May` of two or more instructions, whose one instruction is the same verb as the `May`'s last, goes inside the `May` after that instruction and replaces it alone (`ast::instead_in_may`)

**Status:** settled (b82, the b76 review's finding): the replacement restates only "put that card", so the search, the reveal and the shuffle still happen (CR 614.1a); standing after the whole `May` it replaced the option itself, so with a Dragon nothing was searched and an unfound card was moved. It also brings the found card's binder inside the `May` ([branch-binds]). One that restates every instruction is [instead-restates]; one after a single-instruction `May` (Court of Bounty, Composer of Spring) replaces the option, as before. 1 tree
