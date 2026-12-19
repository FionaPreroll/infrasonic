### Security

- Android: only a Wi-Fi with a password becomes a known network for talking to TVs, also
  when pairing there; an open one is allowed only until the phone leaves it, as anyone can open
  a network of the same name. The phone's Rust library refuses pairing, connections and the
  relay where the app has not allowed the network, and what each TV was allowed (the relay, the
  music on the phone) is now kept with the TV and forgotten with it.
