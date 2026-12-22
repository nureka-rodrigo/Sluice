# New-device alert design (phase D)

Date: 2026-12-23. All choices here are proposals made while the user was away, and may be changed.

## Intent

A player wants to know when something they do not recognise is on their home network.

**Non-goals:** naming the device or its maker, blocking it, a map of the network.

**Anti-goals:** scanning the network. A list of strangers' devices from a café.

## Behaviour

- The service reads the neighbor table Windows keeps, every minute, in a task of its own. Nothing is sent, so a device that never talks to this PC or broadcasts is not seen.
- Only networks whose category is Private are read, and this PC's own adapters are left out.
- A network is only remembered until it has been watched, with devices heard, in 8 separate hours. Hours are counted, not time passed, so a PC that is mostly off, or a clock set right later, does not end or stall the learning.
- After that, a MAC address not seen on that network raises an alert with its address. At most 5 a day for a network, and more than 3 at once are told as a number. One there is no room for is told on a later day.
- The alert is in the list for everyone, as the other alerts are. The notification is off until switched on.

## Approaches

An active sweep of the subnet finds every device and sends hundreds of packets. Reading the table finds those that have spoken, and sends none. The second was picked.

## Limits

Some phones change their MAC address from time to time, and then look new. The router counts as a device, so replacing it raises an alert.
