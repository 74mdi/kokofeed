package dev.pages.kokofeed

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Every branch of the failure mapping, held to words only that branch produces.
 *
 * Decision 057: this mapping had never fired a single branch, because each compared a capitalised
 * sentence against a lower case literal, and the fallback printed something close enough that the
 * screen looked right. A test that only asked "is there a sentence" would have passed the whole
 * time, so each case here asserts the advice written for that branch and nothing generic.
 */
class AdviceTest {
    @Test
    fun an_unreachable_server_gets_its_own_advice() {
        val sentence = adviceSentence("Could not reach the server: connection timed out")
        assertEquals("Could not reach that server. Check the address, or try again in a moment.", sentence)
    }

    @Test
    fun a_private_address_says_what_it_is() {
        val sentence = adviceSentence("That server address is not allowed (it points at a private or local network)")
        assertEquals("That address points at a private network, so the app will not connect to it.", sentence)
    }

    @Test
    fun a_certificate_refusal_gets_the_advice_written_for_it() {
        val sentence = adviceSentence(
            "reason=That server's certificate was refused: error sending request: client error (Connect): invalid peer certificate: UnknownIssuer",
        )
        assertTrue(sentence, sentence.contains("If you run that server yourself"))
        // The fallback prints only the first clause, so this sentence is proof the branch ran.
        assertTrue(sentence, sentence.contains("otherwise there is nothing to retry"))
    }

    @Test
    fun a_bad_address_is_not_reported_as_a_network_problem() {
        val sentence = adviceSentence("That address is not a valid web address")
        assertEquals("That does not look like a web address.", sentence)
    }

    @Test
    fun a_slow_server_and_a_redirect_each_say_their_own_thing() {
        assertEquals(
            "That server took too long to answer. Try again.",
            adviceSentence("The server took too long to answer"),
        )
        assertEquals(
            "That server redirected somewhere this app will not follow.",
            adviceSentence("The server redirected and redirects are not allowed here"),
        )
    }

    @Test
    fun a_rate_limit_keeps_the_servers_own_words() {
        val sentence = adviceSentence("The server is rate limiting this app, try again in 30 seconds")
        assertTrue(sentence, sentence.startsWith("The server is rate limiting this app"))
        assertTrue(sentence, sentence.contains("30 seconds"))
    }

    @Test
    fun the_fallback_is_not_what_a_known_sentence_returns() {
        // The fallback prints the first clause and nothing else. Anything with advice attached has
        // more than one sentence, so this catches a branch going quiet.
        val sentence = adviceSentence("Could not reach the server: no route to host")
        assertFalse(sentence, sentence == "Could not reach the server")
        assertTrue(sentence, sentence.contains(". "))
    }

    @Test
    fun an_empty_failure_says_where_the_detail_went() {
        assertEquals("Something went wrong. The log has the detail.", adviceSentence(""))
    }
}
