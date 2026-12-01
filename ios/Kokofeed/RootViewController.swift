import AuthenticationServices
import UIKit

private let blueskyClientId = "https://kokofeed.pages.dev/oauth/client-metadata-ios.json"
private let redirect = "dev.pages.kokofeed:/oauth/callback"

/// One post as the core gave it, kept as JSON so it can be handed back for like and boost.
struct Item {
    let account: String
    var post: [String: Any]

    var author: String {
        let profile = post["author"] as? [String: Any] ?? [:]
        let name = profile["display_name"] as? String ?? ""
        return name.isEmpty ? (profile["handle"] as? String ?? "") : name
    }
    var handle: String { (post["author"] as? [String: Any])?["handle"] as? String ?? "" }
    var text: String {
        if let warning = post["content_warning"] as? [String: Any], let text = warning["text"] as? String {
            return "CW: \(text)"
        }
        guard let data = try? JSONSerialization.data(withJSONObject: post),
              let json = String(data: data, encoding: .utf8),
              let plain = try? postPlainText(post: json) else { return "" }
        return plain
    }
    var liked: Bool { (post["viewer"] as? [String: Any])?["liked"] as? Bool ?? false }
    var boosted: Bool { (post["viewer"] as? [String: Any])?["boosted"] as? Bool ?? false }
    var likes: Int { (post["counts"] as? [String: Any])?["likes"] as? Int ?? 0 }
    var boosts: Int { (post["counts"] as? [String: Any])?["boosts"] as? Int ?? 0 }
}

func jsonObject(_ text: String) throws -> [String: Any] {
    guard let data = text.data(using: .utf8),
          let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
        throw FfiError.Failed(reason: "the answer was not valid")
    }
    return object
}

func jsonArray(_ text: String) throws -> [[String: Any]] {
    guard let data = text.data(using: .utf8),
          let list = try JSONSerialization.jsonObject(with: data) as? [[String: Any]] else {
        throw FfiError.Failed(reason: "the answer was not valid")
    }
    return list
}

func jsonText(_ object: Any) throws -> String {
    let data = try JSONSerialization.data(withJSONObject: object)
    return String(decoding: data, as: UTF8.self)
}

/// Shows the sign-in form when there are no accounts, and the home timeline otherwise.
@MainActor
final class RootViewController: UIViewController {
    private let app: Kokofeed
    private var child: UIViewController?

    init() {
        // The keychain adapter and the generated class cannot fail on a working device. If they
        // do, nothing in the app can run, so stopping is the honest outcome.
        guard let app = try? Kokofeed(keystore: KeychainSecrets(), blueskyClientId: blueskyClientId, redirectUri: redirect) else {
            fatalError("Kokofeed could not start")
        }
        self.app = app
        super.init(nibName: nil, bundle: nil)
        title = "Kokofeed"
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        refresh()
    }

    func refresh() {
        let accounts = (try? jsonArray(app.accounts())) ?? []
        if let child {
            child.willMove(toParent: nil)
            child.view.removeFromSuperview()
            child.removeFromParent()
        }
        let next: UIViewController = accounts.isEmpty
            ? SignInViewController(app: app, signedIn: { [weak self] in self?.refresh() })
            : HomeViewController(app: app, accounts: accounts, signedOut: { [weak self] in self?.refresh() })
        addChild(next)
        next.view.frame = view.bounds
        next.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(next.view)
        next.didMove(toParent: self)
        child = next
        navigationItem.rightBarButtonItems = next.navigationItem.rightBarButtonItems
    }
}
